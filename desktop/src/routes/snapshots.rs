// SPDX-License-Identifier: GPL-3.0-only
//! Deterministic samples of real pointer input and the public demo renderer.

use crate::{
    demo::Demo,
    events::Input,
    gallery::Gallery,
    gpu::{Gpu, Result},
};
use egui::{Event, FullOutput, PointerButton, Pos2, Shape};
use miuix::typography::MeshLabels;
use std::path::Path;

/// Select the visible text of the actual control. The title can wrap and
/// pushes all following rows down by a font- and density-dependent amount.
pub(super) fn targets<'a>(
    output: &'a FullOutput,
    labels: &'a MeshLabels,
    label: &'a str,
) -> impl DoubleEndedIterator<Item = Pos2> + 'a {
    output.shapes.iter().filter_map(move |s| {
        let pos = match &s.shape {
            Shape::Text(t) if t.galley.text() == label => t.visual_bounding_rect().center(),
            Shape::Mesh(m) if labels.get(m)?.text() == label => m.calc_bounds().center(),
            _ => return None,
        };
        s.clip_rect.contains(pos).then_some(pos)
    })
}

#[cfg(test)]
pub(super) fn target(output: &FullOutput, label: &str, occurrence: usize) -> Option<Pos2> {
    targets(output, &MeshLabels::default(), label).nth(occurrence)
}

pub(crate) fn capture(folder: &Path) -> Result<()> {
    std::fs::create_dir_all(folder)?;
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    let generation = gpu.generation.clone();
    replay(
        |ctx| generation.install(ctx),
        |file, size, ctx, output| gpu.snapshot(&folder.join(file), size, ctx, output),
    )
}

fn replay(
    setup: impl Fn(&egui::Context),
    mut save: impl FnMut(String, [u32; 2], &egui::Context, FullOutput) -> Result<()>,
) -> Result<()> {
    for (theme, dark) in [("light", false), ("dark", true)] {
        for (name, label, occurrence) in [
            ("row", "Push another Navigation page", 1),
            ("card", "Title", 0),
            ("circle", "Title", 1),
            ("star", "Title", 2),
            ("aosp", "Push another Navigation page", 0),
        ] {
            let ctx = egui::Context::default();
            setup(&ctx);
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
            let mut pos = Pos2::ZERO;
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
                let button = |pressed| Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                };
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
                let (frame, labels) = MeshLabels::capture(|| ctx.run(raw, |ctx| gallery.show(ctx)));
                output.append(frame);
                if i == 1 {
                    pos = targets(&output, &labels, label)
                        .nth(occurrence)
                        .ok_or_else(|| format!("No visible navigation target for {name}"))?;
                }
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
                let file = format!("{theme}-{name}-{phase}.png");
                save(file, size, &ctx, std::mem::take(&mut output))?;
            }
        }
    }
    Ok(())
}

#[test]
fn desktop_navigation_samples_hit_the_visible_controls_and_return() -> Result<()> {
    replay(|_| {}, |_, _, _, _| Ok(()))
}
