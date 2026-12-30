// SPDX-License-Identifier: GPL-3.0-only

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![forbid(unsafe_code)]
#![recursion_limit = "256"]

mod bars;
mod caption;
mod demo;
mod effects;
mod events;
mod examples;
mod gallery;
mod glass_page;
mod gpu;
mod home;
mod host;
mod options;
mod pages;
mod preview;
mod routes;
mod settings;

use events::Input;
use gallery::Gallery;
use gpu::{Gpu, Result};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq)]
struct SnapshotViewport {
    size: [u32; 2],
    density: f32,
}
impl SnapshotViewport {
    const README: Self = Self {
        size: [720, 1563],
        density: 1.75,
    };
    fn parse(value: &str) -> Result<Self> {
        let message = "Expected --viewport=WIDTHxHEIGHT@SCALE";
        let (dims, scale) = value.split_once('@').ok_or(message)?;
        let (w, h) = dims.split_once('x').ok_or(message)?;
        let size = [w.parse::<u32>()?, h.parse::<u32>()?];
        let density = scale.parse::<f32>()?;
        if size.contains(&0)
            || size[0] as u64 * size[1] as u64 > 16_777_216
            || !(0.5..=8.).contains(&density)
        {
            return Err("Invalid viewport size or display density".into());
        }
        Ok(Self { size, density })
    }
}

/// Drive the same egui clock and input path as a live scene at 60 Hz.
/// The default four frames sample at 50 ms. Early captures use stationary
/// layout passes so the fonts and initial widget bounds can settle.
#[derive(Clone, Copy)]
struct SnapshotTime(f64);

impl SnapshotTime {
    fn parse(value: &str) -> Result<Self> {
        let seconds = value.parse::<f64>()?;
        if !(0.0..=60.0).contains(&seconds) {
            return Err("Expected --snapshot-time=SECONDS in 0..=60".into());
        }
        Ok(Self(seconds))
    }

    fn samples(self, before_switch: usize) -> impl Iterator<Item = f64> {
        let steps = (self.0 * 60.).ceil() as usize;
        let warmup = 3usize.saturating_sub(steps);
        let base = before_switch as f64 / 60.;
        (0..before_switch)
            .map(|n| n as f64 / 60.)
            .chain(std::iter::repeat_n(base, warmup))
            .chain((0..steps).map(move |n| (n + before_switch) as f64 / 60.))
            .chain(std::iter::once(base + self.0))
    }
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--action-snapshots") {
        return glass_page::action_frames::capture(Path::new(
            args.get(1).ok_or("Missing action snapshot directory")?,
        ));
    }
    if let Some(mode @ ("--replay-bars" | "--replay-controls" | "--replay-touch")) =
        args.first().map(String::as_str)
    {
        let replay = if mode == "--replay-bars" {
            demo::bar_snapshots::replay
        } else if mode == "--replay-touch" {
            demo::bar_snapshots::replay_touch
        } else {
            demo::bar_snapshots::replay_controls
        };
        return replay(
            Path::new(args.get(1).ok_or("Missing Compose traces")?),
            Path::new(args.get(2).ok_or("Missing replay destination")?),
        );
    }
    if let Some(mode @ ("--bar-snapshots" | "--bar-visibility")) = args.first().map(String::as_str)
    {
        return demo::bar_snapshots::capture(
            Path::new(args.get(1).ok_or("Missing bar snapshot directory")?),
            mode == "--bar-visibility",
        );
    }
    if args.first().is_some_and(|a| a == "--dialog-snapshots") {
        return routes::dialog_snapshots::capture(Path::new(
            args.get(1).ok_or("Missing snapshot directory")?,
        ));
    }
    if args.first().is_some_and(|a| a == "--menu-snapshots") {
        return routes::menu_snapshots::capture(Path::new(
            args.get(1).ok_or("Missing snapshot directory")?,
        ));
    }
    if args.first().is_some_and(|a| a == "--transition-snapshots") {
        return routes::snapshots::capture(Path::new(
            args.get(1).ok_or("Missing snapshot directory")?,
        ));
    }
    let time = args
        .iter()
        .find_map(|s| s.strip_prefix("--snapshot-time="))
        .map(SnapshotTime::parse)
        .transpose()?
        .unwrap_or(SnapshotTime(0.05));
    let viewport = args
        .iter()
        .find_map(|s| s.strip_prefix("--viewport="))
        .map(SnapshotViewport::parse)
        .transpose()?;
    if args.first().is_some_and(|a| a == "--snapshots") {
        let folder = Path::new(args.get(1).ok_or("Missing snapshot directory")?);
        return snapshots(
            folder,
            args.iter().any(|a| a == "--switch-theme"),
            viewport.unwrap_or(SnapshotViewport::README),
            time,
        );
    }
    let ctx = egui::Context::default();
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    let mut ui = Gallery::new(&ctx, args.iter().any(|a| a == "--dark"));
    let page = args
        .iter()
        .find_map(|a| a.strip_prefix("--page="))
        .unwrap_or("0")
        .parse::<usize>()?;
    let custom_caption = args.iter().any(|s| s == "--custom-caption");
    let gallery = args.iter().any(|a| a == "--gallery");
    let readme = args.iter().any(|a| a == "--readme");
    if gallery {
        ui.page = page.min(2);
    } else {
        ui.demo = Some(demo::Demo::new(
            page.min(7),
            args.iter().any(|a| a == "--dark"),
            readme,
        ));
    }
    let bar = args.iter().find_map(|arg| arg.strip_prefix("--bar="));
    if let Some(rail) = args.iter().find_map(|a| a.strip_prefix("--rail=")) {
        ui.demo
            .as_mut()
            .ok_or("--rail requires the main demo")?
            .rail_style(rail)?;
    }
    if args.iter().any(|a| a == "--fixed-theme") {
        ui.demo
            .as_mut()
            .ok_or("--fixed-theme requires the main demo")?
            .fixed_theme();
    }
    let badges = args.iter().any(|arg| arg == "--badges");
    if bar.is_some() || badges {
        ui.demo
            .as_mut()
            .ok_or("Navigation options require the main demo")?
            .navigation(bar.unwrap_or("glass"), badges)?;
    }
    if let Some(route) = args.iter().find_map(|a| a.strip_prefix("--route=")) {
        ui.demo
            .as_mut()
            .ok_or("--route cannot be combined with --gallery")?
            .routes
            .open(route)?;
    }
    if args.first().is_some_and(|a| a == "--benchmark") {
        return gpu::benchmark::run(
            &args,
            viewport.unwrap_or(SnapshotViewport::README),
            &ctx,
            &mut ui,
        );
    }
    if args.first().is_some_and(|a| a == "--snapshot") {
        let path = args.get(1).ok_or("Missing PNG path")?;
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        gpu.generation.install(&ctx);
        let mut input = Input::default();
        let bars_only = args.iter().any(|a| a == "--bars");
        let mut bars = bars::Bars::default();
        if args.iter().any(|a| a == "--profile") {
            bars.docked = 1;
        }
        let size = if bars_only {
            [632, 300]
        } else if readme {
            [720, 1563]
        } else if args.iter().any(|a| a == "--wide") {
            [1100, 750]
        } else if !gallery || args.iter().any(|a| a == "--compact") {
            [420, 840]
        } else {
            [960, 646]
        };
        let SnapshotViewport { size, density } = viewport.unwrap_or(SnapshotViewport {
            size,
            density: if readme { 1.75 } else { 1. },
        });
        let mut output = egui::FullOutput::default();
        for instant in time.samples(0) {
            output.append(ctx.run(input.take(size, density, instant), |ctx| {
                if bars_only {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| bars.show(ui));
                } else if custom_caption {
                    caption::show(ctx, &mut ui, false);
                } else {
                    ui.show(ctx)
                }
            }));
        }
        return gpu.snapshot(Path::new(path), size, &ctx, output);
    }
    let smoke = args.iter().any(|s| s == "--smoke-test");
    let observe_idle = args.iter().any(|s| s == "--observe-idle");
    if observe_idle && !smoke {
        return Err("--observe-idle requires --smoke-test".into());
    }
    host::run(
        ctx,
        ui,
        smoke,
        observe_idle,
        args.iter().any(|s| s == "--two-windows"),
        custom_caption,
        args.iter()
            .find_map(|a| a.strip_prefix("--surface-csv="))
            .map(Path::new),
    )
}

/// Render the README comparison set with a fresh widget state per screen,
/// while reusing the wgpu device and its validation pipeline.
fn snapshots(
    folder: &Path,
    switch_theme: bool,
    viewport: SnapshotViewport,
    time: SnapshotTime,
) -> Result<()> {
    std::fs::create_dir_all(folder)?;
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    let SnapshotViewport { size, density } = viewport;
    for (dark, mode) in [(false, "light"), (true, "dark")] {
        for page in 0..7 {
            let ctx = gpu.context();
            let mut ui = Gallery::new(&ctx, dark);
            ui.demo = Some(demo::Demo::new(page, dark, true));
            let mut input = Input::default();
            // Exercise egui's actual system theme input without recreating
            // the page between the two appearances. Keep cold starts as the
            // default, including for comparisons against older port builds.
            let mut output = egui::FullOutput::default();
            let switch_at = if switch_theme { 4 } else { 0 };
            for (frame, instant) in time.samples(switch_at).enumerate() {
                let mut raw = input.take(size, density, instant);
                let is_dark = if frame < switch_at { !dark } else { dark };
                raw.system_theme = Some(if is_dark {
                    egui::Theme::Dark
                } else {
                    egui::Theme::Light
                });
                output.append(ctx.run(raw, |ctx| ui.show(ctx)));
            }
            gpu.snapshot(
                &folder.join(format!("{mode}{page}.png")),
                size,
                &ctx,
                output,
            )?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod viewport_tests {
    use super::*;
    #[test]
    fn explicit_sampling_preserves_the_default_and_advances_to_a_partial_frame() {
        let samples = |s: &str, intro| {
            SnapshotTime::parse(s)
                .unwrap()
                .samples(intro)
                .collect::<Vec<_>>()
        };
        assert_eq!(samples("0", 0), [0.; 4]);
        assert_eq!(samples("0.05", 0), [0., 1. / 60., 2. / 60., 3. / 60.]);
        let switched = samples("0.05", 4);
        assert_eq!(switched.len(), 8);
        for (n, &time) in switched.iter().enumerate() {
            assert!((time - n as f64 / 60.).abs() < 1e-12);
        }
        let later = samples("2.555", 0);
        assert_eq!(later.len(), 155);
        assert_eq!(later.last(), Some(&2.555));
        assert!(
            later
                .windows(2)
                .all(|w| w[1] > w[0] && w[1] - w[0] < 0.016667)
        );
        for s in ["-1", "61", "NaN", "inf", ""] {
            assert!(SnapshotTime::parse(s).is_err());
        }
    }

    #[test]
    fn viewport_preserves_fractional_density_and_rejects_invalid_allocations() {
        assert_eq!(
            SnapshotViewport::parse("720x1563@1.75").unwrap(),
            SnapshotViewport::README
        );
        for value in [
            "",
            "0x12@2",
            "12x12@NaN",
            "400x300@0",
            "65535x65535@1",
            "1200x800",
        ] {
            assert!(SnapshotViewport::parse(value).is_err(), "{value}");
        }
    }
}
