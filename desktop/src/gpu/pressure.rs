// SPDX-License-Identifier: GPL-3.0-only

//! Count actual image uploads across two contexts, including transient views.

use super::{Gpu, Result};
use crate::{Input, RuntimeShader, ShaderBrush};
use egui::{Color32, ColorImage, LayerId, Rect, pos2, vec2};
use std::{
    cell::Cell,
    env,
    io::{self, Write},
    time::{Duration, Instant},
};

const SIZE: [u32; 2] = [256, 128];
const SIDE: usize = 128;
const WARMUP: usize = 64;

thread_local! {
    static UPLOADS: Cell<(usize, usize)> = const { Cell::new((0, 0)) };
}

// Count the actual direct image API calls, even if the new image isn't admitted.
// A failed paint or device error invalidates the entire process.
pub(crate) fn upload(bytes: usize) {
    UPLOADS.with(|c| {
        let (n, sum) = c.get();
        c.set((n + 1, sum + bytes));
    });
}

fn snapshot(shader: &mut RuntimeShader, serial: usize) -> Result<ShaderBrush> {
    let color = Color32::from_rgb(serial as u8, (serial >> 8) as u8, (serial >> 16) as u8);
    shader.set_image("src", ColorImage::filled([SIDE; 2], color))?;
    Ok(shader.as_brush()?)
}

fn source(case: &str, round: usize, draw: usize) -> usize {
    match case {
        "reverse33" if round % 2 == 1 => 32 - draw,
        "rotate32" => (round + draw) % 32,
        "rolling64" => (round + draw) % 64,
        "pulse64" if round.is_multiple_of(32) => draw + 32,
        _ => draw,
    }
}

#[test]
#[ignore = "requires a wgpu adapter; set MIUIX_BRUSH_CASE and MIUIX_BRUSH_FRAMES for release timing"]
fn brush_pressure() -> Result<()> {
    // The GPU regression run has no benchmark environment. It must still
    // exercise uploads and check the 33-source eviction boundary.
    let timed =
        env::var_os("MIUIX_BRUSH_CASE").is_some() || env::var_os("MIUIX_BRUSH_FRAMES").is_some();
    let (key, frames, warmup) = if timed {
        if cfg!(debug_assertions) {
            return Err("Use a release test binary for timings".into());
        }
        let frames: usize = env::var("MIUIX_BRUSH_FRAMES")?.parse()?;
        if !(64..=3584).contains(&frames) || !frames.is_multiple_of(64) {
            return Err("Expected complete 64-frame cycles".into());
        }
        (env::var("MIUIX_BRUSH_CASE")?, frames, WARMUP)
    } else {
        ("scan33".to_owned(), 4, 1)
    };
    let case = key.as_str();
    let (sources, draws, replace): (usize, usize, usize) = match case {
        "scan32" | "rotate32" => (32, 32, 0),
        "scan33" | "reverse33" => (33, 33, 0),
        "scan64" => (64, 64, 0),
        "replace1" => (32, 32, 1),
        "replace32" => (32, 32, 32),
        "rolling64" | "pulse64" => (64, 32, 0),
        _ => return Err("Unknown brush case".into()),
    };

    let mut gpu = pollster::block_on(Gpu::new(None))?;
    let adapter = gpu.adapter.get_info();
    if timed && adapter.device_type == wgpu::DeviceType::Cpu {
        return Err("Refusing CPU adapter for GPU comparison".into());
    }
    let views = [gpu.context(), gpu.context()];
    let mut inputs = [Input::default(), Input::default()];
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Brush pressure"),
        size: wgpu::Extent3d {
            width: SIZE[0],
            height: SIZE[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let mut shader = RuntimeShader::new(
        "
        @group(0) @binding(0) var src: texture_2d<f32>;
        fn shade(uv: vec2f) -> vec4f {
            let p = min(vec2i(uv * 128.0), vec2i(127));
            return textureLoad(src, p, 0);
        }
        ",
    )?;
    let mut brushes = (0..sources)
        .map(|i| snapshot(&mut shader, i))
        .collect::<Result<Vec<_>>>()?;
    let mut samples = Vec::with_capacity(frames);
    for round in 0..warmup + frames {
        gpu.capabilities()?;
        UPLOADS.with(|c| c.set((0, 0)));
        let start = Instant::now();
        // Rebuild the affected snapshots from new RGBA data. No history of
        // old dynamic sources is kept in a separate vector by this probe.
        for i in 0..replace {
            let slot = (round + i) % 32;
            brushes[slot] = snapshot(&mut shader, sources + round * 32 + i)?;
        }
        let prepared = Instant::now();
        let mut ui = Duration::ZERO;
        let mut submit = Duration::ZERO;
        let split = draws.div_ceil(2);
        for (window, range) in [0..split, split..draws].into_iter().enumerate() {
            let ctx = &views[window];
            let before = Instant::now();
            let raw = inputs[window].take(SIZE, 1., round as f64 / 60.);
            let output = ctx.run(raw, |ctx| {
                let painter = ctx.layer_painter(LayerId::background());
                for (slot, draw) in range.clone().enumerate() {
                    let index = source(case, round, draw);
                    let p = pos2((slot % 8 * 32) as f32, (slot / 8 * 32) as f32);
                    brushes[index]
                        .paint(&painter, Rect::from_min_size(p, vec2(32., 32.)))
                        .unwrap();
                }
            });
            let built = Instant::now();
            ui += built - before;
            assert_eq!(output.platform_output.num_completed_passes, 1);
            gpu.paint(&texture, SIZE, ctx, output);
            submit += built.elapsed();
        }
        let submitted = Instant::now();
        gpu.device.poll(wgpu::PollType::Wait)?;
        let done = Instant::now();
        gpu.capabilities()?;
        let (calls, bytes) = UPLOADS.with(Cell::get);
        assert!((replace..=draws).contains(&calls));
        assert_eq!(bytes, calls * SIDE * SIDE * 4);
        if round == 0 {
            assert_eq!(calls, draws, "cold frame must exercise each input");
        }
        if round >= warmup {
            samples.push((
                calls,
                bytes,
                prepared - start,
                ui,
                submit,
                done - submitted,
                done - start,
            ));
        }
    }

    if !timed {
        for (calls, bytes, ..) in samples {
            assert_eq!((calls, bytes), (1, SIDE * SIDE * 4));
        }
        return Ok(());
    }
    // Avoid stdout and formatting in the measurement loop.
    let mut out = io::stdout().lock();
    writeln!(out, "\nBRUSH1 adapter {adapter:?}")?;
    writeln!(
        out,
        "BRUSH1 case {case} {sources} {draws} {replace} {WARMUP} {frames}"
    )?;
    for (i, (calls, bytes, prepare, ui, submit, wait, total)) in samples.into_iter().enumerate() {
        writeln!(
            out,
            "BRUSH1 row {i} {calls} {bytes} {} {} {} {} {}",
            prepare.as_nanos(),
            ui.as_nanos(),
            submit.as_nanos(),
            wait.as_nanos(),
            total.as_nanos()
        )?;
    }
    Ok(())
}
