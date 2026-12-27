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

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--snapshots") {
        let folder = Path::new(args.get(1).ok_or("Missing snapshot directory")?);
        return snapshots(folder, args.iter().any(|a| a == "--switch-theme"));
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
            page.min(6),
            args.iter().any(|a| a == "--dark"),
            readme,
        ));
    }
    let bar = args.iter().find_map(|arg| arg.strip_prefix("--bar="));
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
    if args.first().is_some_and(|a| a == "--snapshot") {
        let path = args.get(1).ok_or("Missing PNG path")?;
        let mut gpu = pollster::block_on(Gpu::new(None))?;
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
        let mut output = egui::FullOutput::default();
        for frame in 0..4 {
            output.append(ctx.run(
                input.take(size, if readme { 1.75 } else { 1.0 }, frame as f64 / 60.0),
                |ctx| {
                    if bars_only {
                        egui::CentralPanel::default()
                            .frame(egui::Frame::NONE)
                            .show(ctx, |ui| bars.show(ui));
                    } else if custom_caption {
                        caption::show(ctx, &mut ui, false);
                    } else {
                        ui.show(ctx)
                    }
                },
            ));
        }
        return gpu.snapshot(Path::new(path), size, &ctx, output);
    }
    host::run(
        ctx,
        ui,
        args.iter().any(|s| s == "--smoke-test"),
        args.iter().any(|s| s == "--two-windows"),
        custom_caption,
    )
}

/// Render the README comparison set with a fresh widget state per screen,
/// while reusing the wgpu device and its validation pipeline.
fn snapshots(folder: &Path, switch_theme: bool) -> Result<()> {
    std::fs::create_dir_all(folder)?;
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    let size = [720, 1563];
    for (dark, mode) in [(false, "light"), (true, "dark")] {
        for page in 0..7 {
            let ctx = egui::Context::default();
            let mut ui = Gallery::new(&ctx, dark);
            ui.demo = Some(demo::Demo::new(page, dark, true));
            let mut input = Input::default();
            // Exercise egui's actual system theme input without recreating
            // the page between the two appearances. Keep cold starts as the
            // default, including for comparisons against older port builds.
            let mut output = egui::FullOutput::default();
            let switch_at = if switch_theme { 4 } else { 0 };
            for frame in 0..switch_at + 4 {
                let mut raw = input.take(size, 1.75, frame as f64 / 60.);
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
