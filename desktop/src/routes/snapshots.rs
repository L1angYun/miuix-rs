// SPDX-License-Identifier: GPL-3.0-only
//! Deterministic samples of real pointer input and the public demo renderer.

use crate::{
    demo::Demo,
    events::Input,
    gallery::Gallery,
    gpu::{Gpu, Result},
};
use egui::{Event, PointerButton, pos2};
use std::path::Path;

pub(crate) fn capture(folder: &Path) -> Result<()> {
    std::fs::create_dir_all(folder)?;
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    for (theme, dark) in [("light", false), ("dark", true)] {
        for (name, x, y) in [
            ("row", 180., 390.),
            ("card", 64., 492.),
            ("circle", 180., 492.),
            ("star", 296., 492.),
            ("aosp", 180., 125.),
        ] {
            let ctx = egui::Context::default();
            let mut gallery = Gallery::new(&ctx, dark);
            let mut demo = Demo::new(0, dark, false);
            if name == "aosp" {
                demo.transition_style(1);
            }
            demo.routes.open("Navigation test")?;
            gallery.demo = Some(demo);
            let size = [735, 1470];
            let mut input = Input::default();
            let mut output = egui::FullOutput::default();
            let pos = pos2(x, y);
            let button = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            for (i, time) in [
                0., 0.04, 0.08, 0.12, 0.16, 0.187, 0.22, 0.24, 0.30, 0.72, 0.74, 0.78, 1.3,
            ]
            .into_iter()
            .enumerate()
            {
                let mut raw = input.take(size, 1.75, time);
                raw.system_theme = Some(if dark {
                    egui::Theme::Dark
                } else {
                    egui::Theme::Light
                });
                raw.events = match i {
                    2 => vec![Event::PointerMoved(pos), button(true)],
                    3 => vec![button(false)],
                    4 => vec![Event::PointerGone],
                    10 => vec![Event::Key {
                        key: egui::Key::Escape,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Default::default(),
                    }],
                    _ => vec![],
                };
                output.append(ctx.run(raw, |ctx| gallery.show(ctx)));
                let routes = &gallery.demo.as_ref().unwrap().routes;
                if i == 5
                    && (routes.nav.back_stack.len() != 3
                        || (name != "aosp" && routes.anchors.is_empty()))
                {
                    return Err(format!("Missed {name} expansion source at {pos:?}").into());
                }
                if i == 12 && (routes.nav.back_stack.len() != 2 || !routes.anchors.is_empty()) {
                    return Err(format!("Unfinished {name} return").into());
                }
                let phase = match i {
                    1 if name == "star" => "origin",
                    5 if name != "aosp" => "handoff",
                    7 => "enter",
                    11 => "exit",
                    12 if name == "star" => "restored",
                    _ => continue,
                };
                let file = folder.join(format!("{theme}-{name}-{phase}.png"));
                gpu.snapshot(&file, size, &ctx, std::mem::take(&mut output))?;
            }
        }
    }
    Ok(())
}
