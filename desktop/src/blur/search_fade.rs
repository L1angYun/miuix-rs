// SPDX-License-Identifier: GPL-3.0-only
//! Resolve the empty GlassPage search surface from the already composed
//! screen. Layer alpha applies once even to overlapping glyphs and glass.

use super::{Blur, Boundary, Capture, FilterPass, Params};
use crate::gpu::marker;
use egui::{ClippedPrimitive, Color32, Rect, Ui, epaint::Primitive};
use wgpu::{Device, Queue, TextureFormat};

fn covers(ui: &Ui, rect: Rect) -> bool {
    let screen = ui.ctx().screen_rect();
    let bounds = rect.intersect(ui.clip_rect());
    let px = |p: egui::Pos2| (p.to_vec2() * ui.pixels_per_point()).round();
    px(bounds.min) == px(screen.min) && px(bounds.max) == px(screen.max)
}

/// Mark the start of a full-window search fade. Pair a successful start with
/// [`end_search_fade`] after painting the search surface.
pub fn begin_search_fade(ui: &Ui, bounds: Rect, opacity: f32) -> bool {
    if opacity <= 0. || !ui.is_enabled() || ui.opacity() != 1. || !covers(ui, bounds) {
        return false;
    }
    let page = miuix::Palette::of(ui).page_surface;
    ui.painter()
        .add(marker(bounds, Boundary::FadeStart(page, opacity)));
    true
}

/// Complete a search fade started by [`begin_search_fade`].
pub fn end_search_fade(ui: &Ui) {
    let rect = ui.max_rect();
    if covers(ui, rect) && ui.opacity() > 0. && ui.opacity() < 1. {
        let surface = miuix::Colors::of(ui).surface;
        ui.painter()
            .add(marker(rect, Boundary::FadeEnd(surface, ui.opacity())));
    }
}

pub(super) struct Fade {
    start: usize,
    end: usize,
    weights: u32,
    params: Params,
}

impl Fade {
    pub(super) fn new(
        fills: &[ClippedPrimitive],
        start: usize,
        page: Color32,
        surface: Color32,
        opacity: f32,
        progress: f32,
    ) -> Option<Self> {
        if fills.is_empty() || page.a() != 255 || surface.a() != 255 {
            return None;
        }
        // A popup, another window or a page transition can intervene between
        // the page layer and the modal. Leave such compositions untouched.
        let colors = [
            page.gamma_multiply(1. - opacity),
            surface.gamma_multiply(progress),
        ];
        for job in fills {
            let Primitive::Mesh(mesh) = &job.primitive else {
                return None;
            };
            if mesh.texture_id != egui::TextureId::default()
                || mesh
                    .vertices
                    .iter()
                    .any(|v| v.color != Color32::TRANSPARENT && !colors.contains(&v.color))
            {
                return None;
            }
        }
        let mut params = Params::default();
        params[..4].copy_from_slice(&page.to_array().map(f32::from));
        params[4..8].copy_from_slice(&surface.to_array().map(f32::from));
        // Only two bytes animate. Pass them as the instance index of the
        // direct draw so the uniform is stable across frames of one theme.
        let byte = |a: f32| (a.clamp(0., 1.) * 255.).round() as u32;
        Some(Self {
            start,
            end: start + fills.len(),
            weights: (byte(opacity) << 8) | byte(progress),
            params,
        })
    }
}

pub(crate) struct Resolve {
    pub end: usize,
    weights: u32,
    pipeline: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
}

impl Resolve {
    pub fn paint(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.draw(0..3, self.weights..self.weights + 1);
    }
}

impl Blur {
    pub(in crate::gpu) fn resolve_search(
        &mut self,
        generation: &std::sync::Arc<miuix::RenderDevice>,
        device: &Device,
        queue: &Queue,
        captures: &mut Vec<Capture>,
    ) -> Option<Resolve> {
        let fade = self.search_fade.take()?;
        let t = self.targets.as_mut()?;
        if !matches!(
            t.format,
            TextureFormat::Bgra8Unorm | TextureFormat::Rgba8Unorm
        ) {
            return None;
        }
        // This Blur owns one immutable shader module and this cache is
        // dedicated to search_fade, so only the output format varies.
        let pipeline = self
            .search_pipelines
            .get_or_compile(generation, t.format, |&format| {
                Self::pipeline_for(device, &self.shader, "search_fade", format)
            })?;
        // No private full-resolution target or extra Gaussian passes. The
        // bind group has the same lifetime as the source screen it samples.
        let pass = t.search_pass.get_or_insert_with(|| {
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Search fade"),
                size: size_of::<Params>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Search fade"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&t.source),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: buffer.as_entire_binding(),
                    },
                ],
            });
            FilterPass {
                bind,
                buffer,
                uploaded: None,
                #[cfg(test)]
                uploads: 0,
            }
        });
        pass.update(queue, fade.params);
        // This full-scene read belongs after the last blur. Register it
        // before scheduling scissors so a previous partial bar capture
        // cannot leave stale pixels outside its bounds. Ordinary prefixes
        // can then extend in place. An isolated draw forces a full replay.
        captures.push(Capture {
            index: fade.start,
            isolated_from: None,
            direct: Some(t.scene.clone()),
            layer: None,
        });
        Some(Resolve {
            end: fade.end,
            weights: fade.weights,
            pipeline: pipeline.clone(),
            bind: pass.bind.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{CentralPanel, Context, Event, Frame, Key, Modifiers, Pos2, RawInput, vec2};
    use miuix::{GlassSearchOverlay, Palette};

    // Both local handles expire before submit. The left mask is still
    // needed for the navigation capture that feeds the search fade.
    fn retired_group(
        ctx: &Context,
        right: impl Fn(&egui::Painter, Rect),
    ) -> (egui::FullOutput, egui::TextureId, egui::TextureId) {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(64., 32.));
        let mut ids = None;
        let output = ctx.run(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                let load = |color| {
                    ctx.load_texture(
                        "temporary icon",
                        egui::ColorImage::filled([2, 2], color),
                        egui::TextureOptions::LINEAR,
                    )
                };
                let icon = load(Color32::RED);
                let obsolete = load(Color32::BLUE);
                ids = Some((icon.id(), obsolete.id()));
                let p = ctx.layer_painter(egui::LayerId::background());
                let slot = p.add(egui::Shape::Noop);
                p.image(
                    icon.id(),
                    Rect::from_min_size(Pos2::ZERO, vec2(32., 32.)),
                    Rect::from_min_max(Pos2::ZERO, egui::pos2(1., 1.)),
                    Color32::WHITE,
                );
                right(&p, Rect::from_min_max(egui::pos2(32., 0.), screen.max));
                crate::gpu::nav_filter(
                    &p,
                    slot,
                    &[
                        screen.left_top(),
                        screen.right_top(),
                        screen.right_bottom(),
                        screen.left_bottom(),
                    ],
                    1.,
                );
                p.add(marker(screen, Boundary::FadeStart(Color32::BLACK, 0.5)));
                p.rect_filled(screen, 0., Color32::BLACK.gamma_multiply(0.5));
                p.add(marker(screen, Boundary::FadeEnd(Color32::BLACK, 0.5)));
            },
        );
        let (icon, obsolete) = ids.unwrap();
        (output, icon, obsolete)
    }

    #[test]
    fn retired_navigation_icon_survives_until_the_prefix_is_drawn() {
        let ctx = Context::default();
        let (out, icon, obsolete) = retired_group(&ctx, |p, rect| {
            p.rect_filled(rect, 0., Color32::GREEN);
        });
        let jobs = ctx.tessellate(out.shapes, out.pixels_per_point);
        let mut delta = out.textures_delta;
        for id in [icon, obsolete] {
            assert!(delta.free.contains(&id));
            assert!(delta.set.iter().any(|entry| entry.0 == id));
        }
        crate::gpu::prune_retired_uploads(&mut delta, &jobs);
        assert!(delta.set.iter().any(|entry| entry.0 == icon));
        assert!(!delta.set.iter().any(|entry| entry.0 == obsolete));
        assert!(delta.free.contains(&icon) && delta.free.contains(&obsolete));
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn retired_navigation_icon_and_runtime_shader_replay_through_fade() -> crate::gpu::Result<()> {
        let mut gpu = pollster::block_on(crate::gpu::Gpu::new(None))?;
        let ctx = gpu.context();
        let mut shader = crate::RuntimeShader::new(
            "@group(0) @binding(0) var src: texture_2d<f32>;
             fn shade(uv: vec2f) -> vec4f { return textureLoad(src, vec2i(0), 0); }",
        )?;
        shader.set_image("src", egui::ColorImage::filled([1, 1], Color32::GREEN))?;
        let brush = shader.as_brush()?;
        let (out, icon, obsolete) = retired_group(&ctx, |p, rect| brush.paint(p, rect).unwrap());
        let pixels = gpu.readback([64, 32], &ctx, out)?;
        let targets = gpu.blur.as_ref().unwrap().targets.as_ref().unwrap();
        assert_eq!(targets.groups.len(), 1);
        assert!(targets.search_pass.is_some());
        // With black page and surface, the three integer blends in
        // search_fade take a fully saturated channel through 128, 64, 31.
        for (x, expected) in [(16usize, [31u8, 0, 0, 255]), (48, [0, 31, 0, 255])] {
            let offset = (16 * 64 + x) * 4;
            assert_eq!(&pixels[offset..offset + 4], &expected);
        }
        assert!(gpu.renderer.texture(&icon).is_none());
        assert!(gpu.renderer.texture(&obsolete).is_none());
        Ok(())
    }

    // Draw the real modal and its empty content layer. Opaque channel ramps
    // below the header exercise rounding across low and high contrast text.
    fn transition(
        palette: Palette,
        mut check: impl FnMut(&Context, egui::FullOutput, f32, f32, Color32),
    ) {
        let ctx = Context::default();
        palette.apply(&ctx);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(512., 120.));
        let mut open = true;
        let mut query = String::new();
        for (time, back) in [
            (0., false),
            (0.042, false),
            (0.12, false),
            (0.5, true),
            (0.561, false),
            (0.62, false),
            (0.71, false),
        ] {
            let mut input = RawInput {
                screen_rect: Some(screen),
                time: Some(time),
                ..Default::default()
            };
            if back {
                input.events.push(Event::Key {
                    key: Key::BrowserBack,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                });
            }
            let (mut alpha, mut progress, mut surface) = (1., 0., Color32::TRANSPARENT);
            let output = ctx.run(input, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let overlay = GlassSearchOverlay::new("surface transfer");
                    let (opacity, scale, _) = overlay.page_transition(ctx);
                    alpha = opacity;
                    surface = miuix::Colors::of(ui).surface;
                    for i in 0..=255u8 {
                        let rect = Rect::from_min_size(
                            egui::pos2(2. * f32::from(i), 0.),
                            vec2(2., screen.height()),
                        );
                        ui.painter()
                            .rect_filled(rect, 0., Color32::from_rgb(i, 255 - i, i / 2));
                    }
                    let fading = scale < 1. && begin_search_fade(ui, screen, alpha);
                    if alpha > 0. && alpha < 1. {
                        ui.painter().rect_filled(
                            screen,
                            0.,
                            palette.page_surface.gamma_multiply(1. - alpha),
                        );
                    }
                    let result = overlay
                        .show(ctx, &mut open, &mut query, |ui, _| {
                            if fading {
                                end_search_fade(ui);
                            }
                        })
                        .unwrap();
                    progress = result.progress;
                });
            });
            assert_eq!(open, time < 0.5);
            check(&ctx, output, alpha, progress, surface);
        }
    }

    #[test]
    fn enter_and_back_bound_only_the_three_search_fills() {
        for palette in [Palette::LIGHT, Palette::DARK] {
            let mut frames = 0;
            let mut palette_params = None;
            transition(palette, |ctx, output, alpha, progress, surface| {
                let jobs = ctx.tessellate(output.shapes, output.pixels_per_point);
                let mut start = None;
                for (index, job) in jobs.iter().enumerate() {
                    match super::super::boundary(job) {
                        Some(Boundary::FadeStart(_, _)) => start = Some(index + 1),
                        Some(Boundary::FadeEnd(_, value)) => {
                            let start = start.unwrap();
                            assert_eq!(value, progress);
                            let compose = |fills: &[ClippedPrimitive]| {
                                Fade::new(
                                    fills,
                                    start,
                                    palette.page_surface,
                                    surface,
                                    alpha,
                                    progress,
                                )
                            };
                            let fade = compose(&jobs[start..index]).expect("one full-screen fade");
                            if let Some(previous) = palette_params.replace(fade.params) {
                                assert_eq!(previous, fade.params);
                            }
                            assert_eq!(fade.weights >> 8, (alpha * 255.).round() as u32);
                            assert_eq!(fade.weights & 255, (progress * 255.).round() as u32);
                            assert!(compose(&jobs[start - 1..index]).is_none());
                            frames += 1;
                        }
                        _ => {}
                    }
                }
            });
            assert_eq!(frames, 5);
        }
    }

    #[test]
    fn clipped_or_split_search_falls_back_to_the_regular_fills() {
        let ctx = Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1280., 800.));
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let mut pane = screen;
                    pane.min.x = screen.center().x;
                    assert!(!begin_search_fade(ui, pane, 0.5));
                    assert!(!begin_search_fade(ui, screen, 0.));
                    ui.shrink_clip_rect(pane);
                    assert!(!begin_search_fade(ui, screen, 0.5));
                });
            },
        );
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn switching_search_formats_reuses_only_the_pipeline() -> crate::gpu::Result<()> {
        let mut gpu = pollster::block_on(crate::gpu::Gpu::new(None))?;
        let mut blur = Blur::new(&gpu.device);
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [48, 32],
            pixels_per_point: 1.,
        };
        let mut resolve = |format| {
            blur.targets(
                &gpu.device,
                &mut gpu.renderer,
                &screen,
                format,
                super::super::GlassMaterial::Thin(false),
            );
            blur.search_fade = Some(Fade {
                start: 0,
                end: 1,
                weights: 0,
                params: Params::default(),
            });
            blur.resolve_search(&gpu.generation, &gpu.device, &gpu.queue, &mut Vec::new())
                .unwrap()
        };
        let rgba = resolve(TextureFormat::Rgba8Unorm);
        let same = resolve(TextureFormat::Rgba8Unorm);
        assert_eq!(rgba.pipeline, same.pipeline);
        assert_eq!(rgba.bind, same.bind);
        let bgra = resolve(TextureFormat::Bgra8Unorm);
        let again = resolve(TextureFormat::Rgba8Unorm);
        assert_ne!(rgba.pipeline, bgra.pipeline);
        assert_eq!(rgba.pipeline, again.pipeline);
        // Reusing the old bind group here would sample the retired scene.
        assert_ne!(rgba.bind, again.bind);
        Ok(())
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn search_resumes_a_partial_bar_capture_and_matches_full_replay() -> crate::gpu::Result<()> {
        use super::super::{target_texture, work::Counts};
        let mut gpu = pollster::block_on(crate::gpu::Gpu::new(None))?;
        let size = [512, 120];
        let target = target_texture(
            &gpu.device,
            "Search replay",
            size,
            TextureFormat::Rgba8Unorm,
        );
        transition(Palette::DARK, |ctx, mut output, _, _, _| {
            let start = output.shapes.iter().position(|s| {
                matches!(&s.shape, egui::Shape::Callback(cb)
                if matches!(cb.callback.downcast_ref::<Boundary>(),Some(Boundary::FadeStart(..))))
            });
            let Some(index) = start else {
                gpu.readback(size, ctx, output).unwrap();
                return;
            };
            // Leave most of the page outside the final navigation filter's
            // sampling region, including the bottom of the channel ramp.
            let area = Rect::from_min_size(Pos2::ZERO, vec2(64., 15.));
            output.shapes.insert(
                index,
                egui::epaint::ClippedShape {
                    clip_rect: area,
                    shape: egui::Shape::image(
                        crate::gpu::NAV_BLUR,
                        area,
                        Rect::from_min_size(Pos2::ZERO, egui::Vec2::splat(0.125)),
                        Color32::WHITE,
                    ),
                },
            );
            let mut reference = None;
            for full in [false, true] {
                gpu.blur
                    .get_or_insert_with(|| Blur::new(&gpu.device))
                    .full_region = full;
                let mut counts = Counts::default();
                let mut frame = output.clone();
                frame.textures_delta.free.clear();
                gpu.paint_with(&target, size, ctx, frame, &mut counts);
                output.textures_delta.set.clear();
                let fields = counts.fields();
                let field = |name: &str| fields.iter().find(|(k, _)| *k == name).unwrap().1;
                assert_eq!(field("scene_requests"), 2);
                assert_eq!(field("scene_resumes"), u64::from(!full));
                assert_eq!(field("screen_draws"), 1);
                assert_eq!(field("screen_pixels"), u64::from(size[0] * size[1]));
                let mut sample = output.clone();
                if !full {
                    sample.textures_delta.free.clear();
                }
                let pixels = gpu.readback(size, ctx, sample).unwrap();
                if let Some(old) = &reference {
                    assert!(&pixels == old);
                } else {
                    reference = Some(pixels);
                }
            }
        });
        Ok(())
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn enter_and_back_preserve_layer_rounding_for_every_byte() -> crate::gpu::Result<()> {
        let mut gpu = pollster::block_on(crate::gpu::Gpu::new(None))?;
        for palette in [Palette::LIGHT, Palette::DARK] {
            transition(palette, |ctx, output, alpha, progress, surface| {
                let bytes = gpu.readback([512, 120], ctx, output).unwrap();
                if alpha == 0. || progress == 0. {
                    return;
                }
                let targets = gpu.blur.as_ref().unwrap().targets.as_ref().unwrap();
                assert_eq!(targets.search_pass.as_ref().unwrap().uploads, 1);
                let layer = |src: u32, dst: u32, alpha: f32| {
                    let w = (alpha * 255.).round() as u32 + 1;
                    (src * w + dst * (256 - w)) / 256
                };
                let mask = surface.gamma_multiply_u8((progress * 255.).round() as u8);
                for i in 0..=255u8 {
                    let j = (100 * 512 + usize::from(i) * 2) * 4;
                    for (k, channel) in [i, 255 - i, i / 2].into_iter().enumerate() {
                        let page = layer(channel.into(), palette.page_surface[k].into(), alpha);
                        let shield = u32::from(mask[k]) + page * (256 - u32::from(mask.a())) / 256;
                        let expected = layer(surface[k].into(), shield, progress);
                        assert_eq!(
                            u32::from(bytes[j + k]),
                            expected,
                            "channel {k} at {i}, progress {progress}"
                        );
                    }
                }
            });
        }
        Ok(())
    }
}
