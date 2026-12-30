// SPDX-License-Identifier: GPL-3.0-only

//! Warmed, sequential frame latency for the normal egui and wgpu drawing path.
//! The explicit completion fence measures end-to-end work without a swapchain,
//! vsync, PNG readback, disk I/O or an in-flight queue of earlier frames.

use super::{Gpu, Result, blur::work::Counts};
use crate::{
    Gallery, Input, SnapshotViewport,
    demo::benchmark_trace::{Action, Trace},
};
use egui::{Context, Event, MouseWheelUnit, RawInput, vec2};
use std::{
    fs::File,
    io::{BufWriter, Write},
    time::{Duration, Instant},
};

const WARMUP: usize = 30;
const DEFAULT_FRAMES: usize = 120;

fn frames(args: &[String]) -> Result<usize> {
    let count = args
        .iter()
        .find_map(|s| s.strip_prefix("--frames="))
        .map(str::parse::<usize>)
        .transpose()?
        .unwrap_or(DEFAULT_FRAMES);
    if !(1..=3600).contains(&count) {
        return Err("Expected --frames=1..3600".into());
    }
    Ok(count)
}

fn scroll(raw: &mut RawInput, index: usize) {
    // Feed line events at 10 Hz. Reverse after ten steps so every 120
    // measured frames contain a full out-and-back sequence.
    if !index.is_multiple_of(6) {
        return;
    }
    let center = raw.screen_rect.expect("benchmark viewport").center();
    raw.events.push(Event::PointerMoved(center));
    raw.events.push(Event::MouseWheel {
        unit: MouseWheelUnit::Line,
        delta: vec2(0., if index % 120 < 60 { -3. } else { 3. }),
        modifiers: Default::default(),
    });
}

struct Sample {
    action: Action,
    ui: Duration,
    submit: Duration,
    wait: Duration,
    total: Duration,
    shapes: usize,
    passes: usize,
    texture_bytes: usize,
    uploads: usize,
    pixels: usize,
    frees: usize,
    repaint: Duration,
    full_first: bool,
    replay: Duration,
    replay_submit: Duration,
    work: Counts,
    replay_work: Counts,
}

const SUBMIT_FIELDS: [&str; 4] = [
    "tessellate_ns",
    "encode_ns",
    "queue_submit_ns",
    "submit_other_ns",
];

fn write_submit_parts(file: &mut impl Write, work: &Counts, submit: Duration) -> Result<()> {
    let parts = work
        .submit_parts(submit)
        .ok_or("Incomplete or inconsistent submit timings")?;
    for part in parts {
        write!(file, ",{}", part.as_nanos())?;
    }
    Ok(())
}

pub(crate) fn run(
    args: &[String],
    SnapshotViewport { size, density }: SnapshotViewport,
    ctx: &Context,
    gallery: &mut Gallery,
) -> Result<()> {
    let dest = args.get(1).ok_or("Missing benchmark CSV path")?;
    let count = frames(args)?;
    let trace = Trace::prepare(args, count, ctx, gallery)?;
    let wheel = args.iter().any(|s| s == "--scroll");
    let compare = args.iter().any(|s| s == "--compare-blur");
    let timing = args.iter().any(|s| s == "--submit-timing");
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    let [width, height] = size;
    gpu.generation.install(ctx);
    if !gpu.capabilities()?.texture_fits(size) {
        return Err("Benchmark viewport exceeds GPU texture limits".into());
    }
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Miuix benchmark"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let mut input = Input::default();
    let mut samples = Vec::with_capacity(count);
    let mut allocations = [None, None];
    for index in 0..WARMUP + count {
        gpu.capabilities()?;
        let mut raw = input.take(size, density, index as f64 / 60.);
        if wheel && index >= WARMUP {
            scroll(&mut raw, index - WARMUP);
        }
        let step = trace.zip(index.checked_sub(WARMUP));
        let action = if let Some((trace, frame)) = step {
            trace.input(ctx, &mut raw, frame)?
        } else {
            Action::Coast
        };
        let start = Instant::now();
        let mut output = ctx.run(raw, |ctx| gallery.show(ctx));
        let built = Instant::now();
        if let Some((trace, frame)) = step {
            trace.verify(ctx, gallery, frame)?;
        }
        let shapes = output.shapes.len();
        let passes = output.platform_output.num_completed_passes;
        let uploads = output.textures_delta.set.len();
        let pixels = output
            .textures_delta
            .set
            .iter()
            .map(|(_, delta)| delta.image.width() * delta.image.height())
            .sum();
        let frees = output.textures_delta.free.len();
        let repaint = output
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .map_or(Duration::MAX, |v| v.repaint_delay);
        // A/B uses exactly the same list of shapes and input time. Each
        // texture delta is applied once. ABBA ordering also alternates which
        // renderer pays for uploads on every sixth (scroll input) frame.
        let full_first = compare && matches!(index % 4, 0 | 3);
        let replay = if compare {
            let preset = ctx.data(|d| d.get_temp::<usize>(egui::Id::new("glass-material")));
            let mut copy = output.clone();
            copy.textures_delta.set.clear();
            output.textures_delta.free.clear();
            gpu.blur
                .get_or_insert_with(|| super::blur::Blur::new(&gpu.device))
                .full_region = full_first;
            Some((copy, preset))
        } else {
            None
        };
        let mut work = Counts::for_frame(timing);
        let mut replay_work = Counts::for_frame(timing && compare);
        let drawing = Instant::now();
        gpu.paint_with(&texture, size, ctx, output, &mut work);
        let submitted = Instant::now();
        gpu.device.poll(wgpu::PollType::Wait)?;
        let done = Instant::now();
        gpu.capabilities()?;
        work.snapshot(gpu.blur.as_ref());
        let mut replay_submit = Duration::ZERO;
        let replay = if let Some((copy, preset)) = replay {
            if let Some(index) = preset {
                super::glass_preview(ctx, index);
            }
            gpu.blur.as_mut().expect("prepared comparison").full_region = !full_first;
            let second = Instant::now();
            gpu.paint_with(&texture, size, ctx, copy, &mut replay_work);
            let replay_submitted = timing.then(Instant::now);
            gpu.device.poll(wgpu::PollType::Wait)?;
            let elapsed = second.elapsed();
            if let Some(end) = replay_submitted {
                replay_submit = end - second;
            }
            gpu.capabilities()?;
            replay_work.snapshot(gpu.blur.as_ref());
            elapsed
        } else {
            Duration::ZERO
        };
        if index >= WARMUP {
            // Count managed images after the timing fence. Native wgpu
            // attachments are tracked separately by the allocator report.
            let texture_bytes = ctx
                .tex_manager()
                .read()
                .allocated()
                .map(|(_, meta)| meta.bytes_used())
                .sum();
            samples.push(Sample {
                action,
                ui: built - start,
                submit: submitted - drawing,
                wait: done - submitted,
                total: (built - start) + (done - drawing),
                shapes,
                passes,
                texture_bytes,
                uploads,
                pixels,
                frees,
                repaint,
                full_first,
                replay,
                replay_submit,
                work,
                replay_work,
            });
        }
        if index + 1 == WARMUP || index + 1 == WARMUP + count {
            allocations[usize::from(index >= WARMUP)] = gpu
                .device
                .generate_allocator_report()
                .map(|r| (r.total_allocated_bytes, r.total_reserved_bytes));
        }
    }

    let mut file = BufWriter::new(File::create(dest)?);
    let adapter = gpu.adapter.get_info();
    writeln!(
        file,
        "# {}, {:?}, {}x{}@{}, scroll={}, warmup={}, compare_blur={}",
        adapter.name, adapter.backend, width, height, density, wheel, WARMUP, compare
    )?;
    if let Some(trace) = trace {
        writeln!(file, "# trace={}", trace.name())?;
    }
    for (name, allocation) in ["warm", "end"].into_iter().zip(allocations) {
        if let Some((live, reserved)) = allocation {
            writeln!(
                file,
                "# {name}, allocated_bytes={live}, reserved_bytes={reserved}"
            )?;
        }
    }
    // Keep the original numeric columns in place for existing CSV readers.
    // A filter pixel is one covered texel in one encoded scissor. It excludes
    // clears, shader tap counts and the unfiltered egui draw list.
    write!(
        file,
        "frame,ui_ns,submit_ns,wait_ns,total_ns,shapes,uploads,upload_pixels,frees,repaint_ns,passes,managed_bytes,full_first,replay_draw_ns"
    )?;
    let prefixes: &[&str] = if compare { &["", "replay_"] } else { &[""] };
    for prefix in prefixes {
        for (name, _) in Counts::default().fields() {
            write!(file, ",{prefix}{name}")?;
        }
    }
    // Append optional columns after both original counter groups.
    if timing {
        for prefix in prefixes {
            for name in SUBMIT_FIELDS {
                write!(file, ",{prefix}{name}")?;
            }
        }
        if compare {
            write!(file, ",replay_submit_ns,replay_wait_ns")?;
        }
    }
    if trace.is_some() {
        write!(file, ",trace_action")?;
    }
    writeln!(file)?;
    for (index, s) in samples.iter().enumerate() {
        write!(
            file,
            "{index},{},{},{},{},{},{},{},{},{},{},{},{},{}",
            s.ui.as_nanos(),
            s.submit.as_nanos(),
            s.wait.as_nanos(),
            s.total.as_nanos(),
            s.shapes,
            s.uploads,
            s.pixels,
            s.frees,
            s.repaint.as_nanos(),
            s.passes,
            s.texture_bytes,
            u8::from(s.full_first),
            s.replay.as_nanos()
        )?;
        for work in [&s.work, &s.replay_work].into_iter().take(prefixes.len()) {
            for (_, value) in work.fields() {
                write!(file, ",{value}")?;
            }
        }
        if timing {
            write_submit_parts(&mut file, &s.work, s.submit)?;
            if compare {
                write_submit_parts(&mut file, &s.replay_work, s.replay_submit)?;
                let wait = s
                    .replay
                    .checked_sub(s.replay_submit)
                    .ok_or("Invalid replay timing")?;
                write!(file, ",{},{}", s.replay_submit.as_nanos(), wait.as_nanos())?;
            }
        }
        if trace.is_some() {
            write!(file, ",{}", s.action as u8)?;
        }
        writeln!(file)?;
    }
    file.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Isolate both navigation stages from the rest of the real scrolling
    /// gallery. Reuse the production input and count all egui layout passes.
    #[test]
    #[ignore = "CPU timings, run alone with --release --ignored --nocapture"]
    fn docked_cpu_profile() {
        let ctx = Context::default();
        ctx.options_mut(|options| options.zoom_with_keyboard = false);
        let mut gallery = Gallery::new(&ctx, false);
        let mut demo = crate::demo::Demo::new(0, false, false);
        demo.navigation("docked", false).unwrap();
        gallery.demo = Some(demo);
        let SnapshotViewport { size, density } = SnapshotViewport::README;
        let mut input = Input::default();
        const FRAMES: usize = 240;
        let mut samples = Vec::with_capacity(FRAMES);
        for index in 0..WARMUP + FRAMES {
            let mut raw = input.take(size, density, index as f64 / 60.);
            if index >= WARMUP {
                scroll(&mut raw, index - WARMUP);
            }
            gallery.demo.as_mut().unwrap().bottom_cpu = Default::default();
            let start = Instant::now();
            let output = ctx.run(raw, |ctx| gallery.show(ctx));
            let ui = start.elapsed();
            let start = Instant::now();
            let jobs = ctx.tessellate(output.shapes, output.pixels_per_point);
            let tessellate = start.elapsed();
            if index >= WARMUP {
                let [measure, show] = gallery.demo.as_ref().unwrap().bottom_cpu;
                let passes = output.platform_output.num_completed_passes;
                let uploads = output.textures_delta.set.len();
                let stages = [measure, show, ui - measure - show, tessellate];
                samples.push((passes, uploads, jobs.len(), stages));
            }
        }
        println!("\nframe,passes,uploads,jobs,measure_ns,show_ns,other_ui_ns,tessellate_ns");
        for (i, (passes, uploads, jobs, stages)) in samples.into_iter().enumerate() {
            let [a, b, c, d] = stages.map(|time| time.as_nanos());
            println!("{i},{passes},{uploads},{jobs},{a},{b},{c},{d}");
        }
    }

    #[test]
    fn trace_inputs_drive_real_demo_widgets_without_a_gpu() {
        for (name, page, count) in [("licenses-a11y", 7, 120), ("icon-clear", 1, 24)] {
            let ctx = Context::default();
            let mut gallery = Gallery::new(&ctx, false);
            gallery.demo = Some(crate::demo::Demo::new(page, false, false));
            let args = [format!("--trace={name}")];
            assert!(Trace::prepare(&args, count - 1, &ctx, &mut gallery).is_err());
            let trace = Trace::prepare(&args, count, &ctx, &mut gallery)
                .unwrap()
                .unwrap();
            let SnapshotViewport { size, density } = SnapshotViewport::README;
            let mut input = Input::default();
            let mut actions = [0; 9];
            for i in 0..WARMUP + count {
                let mut raw = input.take(size, density, i as f64 / 60.);
                if let Some(frame) = i.checked_sub(WARMUP) {
                    actions[trace.input(&ctx, &mut raw, frame).unwrap() as usize] += 1;
                }
                let _ = ctx.run(raw, |ctx| gallery.show(ctx));
                if let Some(frame) = i.checked_sub(WARMUP) {
                    trace.verify(&ctx, &gallery, frame).unwrap();
                }
            }
            if page == 7 {
                assert_eq!(actions, [70, 24, 24, 1, 1, 0, 0, 0, 0]);
            } else {
                assert_eq!(actions, [4, 4, 2, 0, 0, 8, 2, 2, 2]);
            }
        }
    }

    #[test]
    fn constrained_frame_count() {
        assert_eq!(frames(&[]).unwrap(), 120);
        for count in ["0", "-1", "3601", "1.5", ""] {
            assert!(frames(&[format!("--frames={count}")]).is_err());
        }
        assert_eq!(frames(&["--frames=1".into()]).unwrap(), 1);
    }

    #[test]
    fn scroll_trace_reverses_and_returns() {
        let mut input = Input::default();
        let mut offsets = Vec::new();
        for i in 0..120 {
            let mut raw = input.take([720, 1563], 1.75, i as f64 / 60.);
            scroll(&mut raw, i);
            for event in raw.events {
                if let Event::MouseWheel { unit, delta, .. } = event {
                    assert_eq!(unit, MouseWheelUnit::Line);
                    offsets.push((i, delta.y));
                }
            }
        }
        assert_eq!(offsets.len(), 20);
        assert_eq!(offsets[0], (0, -3.));
        assert_eq!(offsets[10], (60, 3.));
        assert_eq!(offsets.iter().map(|e| e.1).sum::<f32>(), 0.);
    }
}
