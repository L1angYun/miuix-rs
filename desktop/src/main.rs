// SPDX-License-Identifier: GPL-3.0-only

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![forbid(unsafe_code)]
#![recursion_limit = "256"]

mod events;
mod gallery;
mod gpu;
mod host;
mod preview;

use events::Input;
use gallery::Gallery;
use gpu::{Gpu, Result};
use std::path::Path;

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let ctx = egui::Context::default();
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    let mut ui = Gallery::new(&ctx, args.iter().any(|a| a == "--dark"));
    if let Some(page) = args.iter().find_map(|a| a.strip_prefix("--page=")) {
        ui.page = page.parse::<usize>()?.min(2);
    }
    if args.first().is_some_and(|a| a == "--snapshot") {
        let path = args.get(1).ok_or("Missing PNG path")?;
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        let mut input = Input::default();
        let size = if args.iter().any(|a| a == "--compact") {
            [432, 860]
        } else {
            [960, 646]
        };
        let mut output = egui::FullOutput::default();
        for frame in 0..4 {
            output.append(ctx.run(input.take(size, 1.0, frame as f64 / 60.0), |ctx| {
                ui.show(ctx)
            }));
        }
        return gpu.snapshot(Path::new(path), size, &ctx, output);
    }
    host::run(ctx, ui, args.iter().any(|s| s == "--smoke-test"))
}
