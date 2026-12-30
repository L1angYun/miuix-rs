// SPDX-License-Identifier: GPL-3.0-only
//! Replay a single finger through the native touch adapter. Never infer
//! motion from the reference timeline or set the list's scroll position.

use super::{
    Event, Gpu, MeshLabels, Path, PointerButton, Result, Scene, SnapshotViewport, body_top, parse,
};
use crate::events::Input;
use egui::{TouchDeviceId, TouchId, TouchPhase};
use std::fmt::Write;

fn translate(input: &mut Input, event: Event) -> Result<()> {
    let (phase, pos) = match event {
        Event::PointerMoved(pos) => (TouchPhase::Move, pos),
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            ..
        } => (
            if pressed {
                TouchPhase::Start
            } else {
                TouchPhase::End
            },
            pos,
        ),
        _ => return Err("Expected a single touch trace".into()),
    };
    if !input.touch(TouchDeviceId(1), TouchId(1), phase, pos, None) {
        return Err("Invalid single-touch event order".into());
    }
    Ok(())
}

pub(crate) fn replay_touch(source: &Path, dest: &Path) -> Result<()> {
    let cases = std::fs::read_to_string(source.join("cases.tsv"))?;
    if cases.is_empty() || cases.lines().count() > 32 {
        return Err("Missing or excessive touch cases".into());
    }
    let SnapshotViewport { size, density } = SnapshotViewport::README;
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    std::fs::create_dir(dest)?;
    for row in cases.lines() {
        let fields: Vec<_> = row.split('\t').collect();
        let [name, theme, kind, _, _, _, _] = fields[..] else {
            return Err("Invalid touch case".into());
        };
        if name.is_empty()
            || name.len() > 24
            || !name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            || !matches!(theme, "light" | "dark")
            || !matches!(kind, "glass" | "original" | "docked")
        {
            return Err("Invalid touch scene".into());
        }
        let recorded = std::fs::read_to_string(source.join(name).join("compose/trace.tsv"))?;
        let out = dest.join(name);
        std::fs::create_dir(&out)?;
        let stem = format!("{theme}-{kind}-scroll");
        let mut scene = Scene::with_insets(theme == "dark", kind, false)?;
        gpu.generation.install(&scene.ctx);
        let mut input = Input::default();
        let mut log = String::from("scene\tframe\tpage\tposition\tbodyTopPx\n");
        for (i, frame) in parse(&recorded)?.into_iter().enumerate() {
            for event in frame.events {
                translate(&mut input, event)?;
            }
            let raw = input.take(size, density, i as f64 / 60.);
            let ((), labels) = MeshLabels::capture(|| scene.advance(raw.events));
            if i >= 3 {
                let top = body_top(&scene.output, &labels)
                    .map_err(|e| format!("{name} frame {i}: {e}"))?;
                let demo = scene.gallery.demo.as_ref().unwrap();
                writeln!(
                    log,
                    "{stem}\t{i}\t{}\t{}\t{top}",
                    super::super::super::LABELS[demo.page],
                    demo.pager.position()
                )?;
            }
            if let Some(stage) = frame.capture {
                gpu.snapshot(
                    &out.join(format!("{stem}-{stage}.png")),
                    size,
                    &scene.ctx,
                    std::mem::take(&mut scene.output),
                )?;
            }
        }
        std::fs::write(out.join("timeline.tsv"), log)?;
    }
    Ok(())
}
