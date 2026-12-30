// SPDX-License-Identifier: GPL-3.0-only

#![forbid(unsafe_code)]
#![recursion_limit = "256"]

//! Native Miuix surfaces for an existing Tauri 2 application.
//!
//! Attach a [`NativeWindow`] inside your application's `Builder::setup`.
//! The callback draws with egui and wgpu, without a WebView. When depending on
//! this package, set `default-features = false` to omit the bundled gallery.
//! See [`NativeWindow::attach`] for an example and event loop requirements.
pub use egui;
pub use gpu::Result;
/// Native rendering hooks for glass, navigation and popup compositing.
/// Texture IDs here are markers for this renderer and are not standalone images.
pub mod compositor {
    pub use crate::gpu::{
        NAV_BLUR, NAV_DOCKED, NAV_FLOATING, NAV_GLASS, OVERLAY_GLASS, SEARCH_GLASS, bar_filter,
        begin_search_fade, dialog_backdrop, end_search_fade, nav_filter, paint_squircle_src_over,
        popup_filter, search_capture, trailing_action_filter,
    };
}
pub use host::{NativeWake, NativeWindow};
pub use miuix;
pub mod shader;
pub use shader::{RuntimeShader, ShaderBrush, ShaderError};
pub use tauri;
mod fonts;
pub use fonts::system_fonts;

#[cfg(feature = "demo")]
mod bars;
#[cfg(feature = "demo")]
mod caption;
#[cfg(feature = "demo")]
mod demo;
#[cfg(feature = "demo")]
mod effects;
mod events;
#[cfg(feature = "demo")]
mod examples;
#[cfg(feature = "demo")]
mod gallery;
#[cfg(feature = "demo")]
mod glass_page;
mod gpu;
#[cfg(feature = "demo")]
mod home;
mod host;
#[cfg(feature = "demo")]
mod options;
#[cfg(feature = "demo")]
mod pages;
#[cfg(feature = "demo")]
mod preview;
#[cfg(feature = "demo")]
mod routes;
#[cfg(feature = "demo")]
mod settings;

use events::Input;
#[cfg(feature = "demo")]
use gallery::Gallery;
use gpu::Gpu;
#[cfg(feature = "demo")]
use std::path::Path;

#[cfg(feature = "demo")]
#[derive(Clone, Copy, Debug, PartialEq)]
struct SnapshotViewport {
    size: [u32; 2],
    density: f32,
}
#[cfg(feature = "demo")]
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

#[cfg(feature = "demo")]
/// Drive the same egui clock and input path as a live scene at 60 Hz.
/// The default four frames sample at 50 ms. Early captures use stationary
/// layout passes so the fonts and initial widget bounds can settle.
#[derive(Clone, Copy)]
struct SnapshotTime(f64);

#[cfg(feature = "demo")]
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

    // PNG export paints only the last sample. Keep egui's full output merge
    // for platform commands, viewport state, scale and deferred texture frees.
    fn render(
        self,
        before_switch: usize,
        mut draw: impl FnMut(usize, f64) -> egui::FullOutput,
    ) -> egui::FullOutput {
        let mut output = egui::FullOutput::default();
        let atlas = egui::TextureId::default();
        for (index, instant) in self.samples(before_switch).enumerate() {
            // Release the previous draw list before building the next one.
            output.shapes = Vec::new();
            let frame = draw(index, instant);
            // A complete font atlas replaces all earlier writes to that
            // texture, including partial updates. No sample has drawn yet.
            if frame
                .textures_delta
                .set
                .iter()
                .any(|(id, image)| *id == atlas && image.pos.is_none())
            {
                output.textures_delta.set.retain(|(id, _)| *id != atlas);
            }
            output.append(frame);
        }
        output
    }
}

#[cfg(feature = "demo")]
#[doc(hidden)]
pub fn run_gallery() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--action-snapshots") {
        return glass_page::action_frames::capture(Path::new(
            args.get(1).ok_or("Missing action snapshot directory")?,
        ));
    }
    if let Some(
        mode @ ("--replay-bars" | "--replay-controls" | "--replay-touch" | "--replay-wheel-clock"),
    ) = args.first().map(String::as_str)
    {
        let replay = if mode == "--replay-bars" {
            demo::bar_snapshots::replay
        } else if mode == "--replay-wheel-clock" {
            demo::bar_snapshots::replay_wheel_clock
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
        let output = time.render(0, |_, instant| {
            ctx.run(input.take(size, density, instant), |ctx| {
                if bars_only {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| bars.show(ui));
                } else if custom_caption {
                    caption::show(ctx, &mut ui, false);
                } else {
                    ui.show(ctx)
                }
            })
        });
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
#[cfg(feature = "demo")]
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
            let switch_at = if switch_theme { 4 } else { 0 };
            let output = time.render(switch_at, |frame, instant| {
                let mut raw = input.take(size, density, instant);
                let is_dark = if frame < switch_at { !dark } else { dark };
                raw.system_theme = Some(if is_dark {
                    egui::Theme::Dark
                } else {
                    egui::Theme::Light
                });
                ctx.run(raw, |ctx| ui.show(ctx))
            });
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

#[cfg(all(feature = "demo", test))]
mod viewport_tests {
    use super::*;

    // Same 420 × 840 scene, theme changes and remount as ColorRetention.kt.
    // Count solid color interiors only. Outlines and glyphs vary by renderer.
    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn color_page_tracks_the_system_card_but_remembers_mounted_swatches() -> Result<()> {
        const SIZE: [u32; 2] = [420, 840];
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        for cold_dark in [true, false] {
            let ctx = gpu.context();
            let mut gallery = Gallery::new(&ctx, cold_dark);
            let mut input = Input::default();
            let mut out = egui::FullOutput::default();
            for frame in 0..=24 {
                let dark = cold_dark || frame >= 4;
                if frame == 0 || frame == 14 {
                    gallery.demo = Some(demo::Demo::new(2, false, false));
                } else if frame == 12 {
                    gallery.demo = None;
                }
                let mut raw = input.take(SIZE, 1., f64::from(frame) / 60.);
                raw.system_theme = Some(if dark {
                    egui::Theme::Dark
                } else {
                    egui::Theme::Light
                });
                out.append(ctx.run(raw, |ctx| {
                    if gallery.demo.is_some() {
                        gallery.show(ctx);
                    }
                }));
                if !matches!(frame, 3 | 11 | 24) {
                    continue;
                }
                let data = gpu.readback(SIZE, &ctx, std::mem::take(&mut out))?;
                let count = |rgb: [u8; 3]| {
                    data.as_chunks::<4>()
                        .0
                        .iter()
                        .filter(|p| p[..3] == rgb)
                        .count()
                };
                let card = count([0x24, 0x24, 0x24]);
                let light = count([0xfd, 0xf6, 0xf4]);
                let deep = count([0x2e, 0x06, 0x03]);
                let dark_swatches = cold_dark || frame == 24;
                eprintln!(
                    "coldDark={cold_dark} frame={frame} darkCard={card} lightError={light} darkError={deep}"
                );
                assert_eq!(card > 2000, dark);
                assert_eq!(light > 2000, !dark_swatches);
                assert_eq!(deep > 2000, dark_swatches);
            }
        }
        Ok(())
    }

    #[test]
    fn switched_snapshot_keeps_platform_and_viewport_commands_and_one_full_atlas() {
        use egui::{OutputCommand, TextureId, ViewportCommand, ViewportId};

        let ctx = egui::Context::default();
        let mut input = Input::default();
        let atlases = |out: &egui::FullOutput| {
            out.textures_delta
                .set
                .iter()
                .filter(|(id, image)| *id == TextureId::default() && image.pos.is_none())
                .count()
        };
        let mut produced = 0;
        let output = SnapshotTime(0.05).render(4, |i, t| {
            let mut raw = input.take([420, 840], 1., t);
            raw.system_theme = Some(if i < 4 {
                egui::Theme::Light
            } else {
                egui::Theme::Dark
            });
            let mut frame = ctx.run(raw, |_| {});
            produced += atlases(&frame);
            frame
                .platform_output
                .commands
                .push(OutputCommand::CopyText(i.to_string()));
            frame
                .viewport_output
                .get_mut(&ViewportId::ROOT)
                .unwrap()
                .commands
                .push(ViewportCommand::Title(i.to_string()));
            frame
        });
        assert!(produced >= 2);
        assert_eq!(atlases(&output), 1);
        let expected = (0..8).map(|i| i.to_string()).collect::<Vec<_>>();
        let copied = output
            .platform_output
            .commands
            .iter()
            .filter_map(|cmd| match cmd {
                OutputCommand::CopyText(text) => Some(text),
                _ => None,
            });
        let titles = output.viewport_output[&ViewportId::ROOT]
            .commands
            .iter()
            .filter_map(|cmd| match cmd {
                ViewportCommand::Title(text) => Some(text),
                _ => None,
            });
        assert!(copied.eq(&expected));
        assert!(titles.eq(&expected));
    }

    #[test]
    fn snapshot_drops_old_meshes_and_preserves_final_draw_and_texture_order() {
        use egui::{Color32, ColorImage, TextureId, TextureOptions, epaint::ImageDelta};
        use std::sync::{Arc, Weak};

        let atlas = TextureId::default();
        let other = TextureId::Managed(7);
        let image = |w| ColorImage::filled([w, 1], Color32::WHITE);
        let full = |w| ImageDelta::full(image(w), TextureOptions::LINEAR);
        let patch = || ImageDelta::partial([0, 0], image(1), TextureOptions::LINEAR);
        let mut previous = Weak::new();
        let output = SnapshotTime(0.).render(0, |i, _| {
            assert!(previous.upgrade().is_none());
            let mut out = egui::FullOutput {
                pixels_per_point: 1. + i as f32 * 0.25,
                ..Default::default()
            };
            let mesh = Arc::new(egui::Mesh::default());
            previous = Arc::downgrade(&mesh);
            out.shapes.push(egui::epaint::ClippedShape {
                clip_rect: egui::Rect::EVERYTHING,
                shape: egui::Shape::Mesh(mesh),
            });
            let delta = &mut out.textures_delta;
            match i {
                0 => delta.set.extend([(atlas, full(2)), (other, full(1))]),
                1 => {
                    delta.set.push((atlas, patch()));
                    delta.free.push(TextureId::Managed(8));
                }
                2 => delta.set.push((atlas, full(4))),
                3 => {
                    delta.set.push((atlas, patch()));
                    delta.free.push(other);
                }
                _ => unreachable!(),
            }
            out
        });
        assert_eq!(output.pixels_per_point, 1.75);
        assert_eq!(output.shapes.len(), 1);
        assert!(matches!(&output.shapes[0].shape, egui::Shape::Mesh(mesh)
            if Arc::ptr_eq(mesh, &previous.upgrade().unwrap())));
        let updates = output.textures_delta.set;
        assert_eq!(updates.len(), 3);
        assert_eq!(updates[0].0, other);
        assert_eq!(updates[1].0, atlas);
        assert_eq!(updates[1].1.image.width(), 4);
        assert_eq!(updates[2].0, atlas);
        assert_eq!(updates[2].1.pos, Some([0, 0]));
        assert_eq!(output.textures_delta.free, [TextureId::Managed(8), other]);
    }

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
