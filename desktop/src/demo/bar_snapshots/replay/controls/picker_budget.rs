// SPDX-License-Identifier: GPL-3.0-only
//! CPU-only NumberPicker texture deltas. No GPU, reference images or external traces.

use super::*;
use egui::TextureId;
use std::{collections::HashMap, env, io::Write as _};

const CASES: [&str; 5] = ["tap", "drag", "boundary", "regrab", "both"];
const KINDS: [&str; 4] = ["all", "atlas", "mask", "other"];

// DENSE_PICKERS from tools/compose-reference/controls.py, in physical pixels.
// Keep the one-frame pause after each press and the hold before release.
pub(super) fn trace(case: &str) -> Result<String> {
    let mut events = [None; 110];
    let mut stroke = |press: usize, x: u32, ys: &[u32], hold: usize| {
        events[press - 1] = Some(("Move", x, ys[0]));
        events[press] = Some(("Press", x, ys[0]));
        for (i, &y) in ys.iter().enumerate().skip(1) {
            events[press + 1 + i] = Some(("Move", x, y));
        }
        events[press + 1 + ys.len() + hold] = Some(("Release", x, *ys.last().unwrap()));
    };
    let last = match case {
        "tap" => {
            stroke(7, 188, &[484], 0);
            57
        }
        "drag" => {
            stroke(7, 188, &[485, 463, 438, 413, 408, 408], 0);
            62
        }
        "boundary" => {
            stroke(
                7,
                188,
                &[
                    410, 385, 378, 375, 374, 373, 372, 371, 368, 371, 372, 373, 374, 375, 378, 388,
                    410, 442, 445, 446, 447, 448, 449, 452,
                ],
                10,
            );
            84
        }
        "regrab" => {
            stroke(7, 188, &[535, 504, 465, 422, 376, 324], 0);
            stroke(20, 188, &[325, 340, 359, 381, 400, 413, 415], 9);
            93
        }
        "both" => {
            stroke(7, 188, &[553, 486, 419, 352, 285], 0);
            stroke(18, 532, &[277, 333, 396, 462, 529], 0);
            109
        }
        _ => return Err("Unknown picker trace".into()),
    };
    let mut trace = String::new();
    for (i, event) in events.into_iter().enumerate().take(last + 1).skip(5) {
        let ns = (i as u64 * 1_000_000_000 + 30) / 60;
        if let Some((kind, x, y)) = event {
            writeln!(
                trace,
                "event\t{i}\t{}\t{kind}\t{x}\t{y}\t0\t0",
                ns / 1_000_000
            )?;
        }
        let stage = match i {
            5 => "idle".to_owned(),
            _ if i == last => "settled".to_owned(),
            _ => format!("t{i}"),
        };
        writeln!(trace, "capture\t{i}\t{ns}\t{stage}")?;
    }
    Ok(trace)
}

// Selected-row changes from the Compose trace, independent of texture output.
fn selected(case: &str, tick: usize) -> &'static str {
    match (case, tick) {
        ("drag", 10..14) | ("boundary", 13..20) | ("regrab", 10) | ("both", 9) => "17∶30",
        ("drag", 14..) | ("regrab", 11..13) | ("both", 10) => "18∶30",
        ("boundary", 28..) => "15∶30",
        ("regrab", 13) | ("both", 11) => "19∶30",
        ("regrab", 14..22) => "01∶30",
        ("regrab", 22..26) => "22∶30",
        ("regrab", 26..) => "21∶30",
        ("both", 12) => "20∶30",
        ("both", 13..20) => "04∶30",
        ("both", 20) => "04∶29",
        ("both", 21) => "04∶28",
        ("both", 22..24) => "04∶27",
        ("both", 24..) => "04∶18",
        _ => "16∶30",
    }
}

#[derive(Default)]
struct Counts {
    created: usize,
    full: usize,
    partial: usize,
    upload: usize,
    pruned: usize,
    frees: usize,
    live: usize,
    bytes: usize,
}

fn measure(
    ctx: &egui::Context,
    output: egui::FullOutput,
    previous: &mut HashMap<TextureId, usize>,
) -> [Counts; 4] {
    let jobs = ctx.tessellate(output.shapes, output.pixels_per_point);
    let mut delta = output.textures_delta;
    let mut rows: [Counts; 4] = Default::default();
    let mut current = HashMap::new();
    for (&id, meta) in ctx.tex_manager().read().allocated() {
        let kind = match meta.name.as_str() {
            "miuix::text-atlas" => 1,
            "miuix::glyph-mask" => 2,
            _ => 3,
        };
        current.insert(id, kind);
        for i in [0, kind] {
            rows[i].live += 1;
            rows[i].bytes += meta.bytes_used();
        }
    }
    // Retain the preceding classification until the last draw and free. A
    // texture born and retired within one interval has no metadata left.
    let kinds = |id: &TextureId| {
        [
            0,
            *current.get(id).or_else(|| previous.get(id)).unwrap_or(&3),
        ]
    };
    let mut created = HashSet::new();
    let bytes = |image: &egui::epaint::ImageDelta| {
        image.image.size().iter().product::<usize>() * image.image.bytes_per_pixel()
    };
    for (id, image) in &delta.set {
        let new = image.pos.is_none() && !previous.contains_key(id) && created.insert(*id);
        for i in kinds(id) {
            rows[i].created += usize::from(new);
            rows[i].pruned += bytes(image);
        }
    }
    crate::gpu::prune_retired_uploads(&mut delta, &jobs);
    for (id, image) in &delta.set {
        for i in kinds(id) {
            rows[i].pruned -= bytes(image);
            rows[i].upload += bytes(image);
            rows[i].full += usize::from(image.pos.is_none());
            rows[i].partial += usize::from(image.pos.is_some());
        }
    }
    for id in &delta.free {
        for i in kinds(id) {
            rows[i].frees += 1;
        }
    }
    assert_eq!(
        previous.len() + created.len(),
        current.len() + delta.free.len()
    );
    *previous = current;
    rows
}

#[test]
fn picker_uploads_distinguish_allocation_patch_and_retirement() {
    use egui::{Color32, ColorImage, Context, TextureOptions};
    let ctx = Context::default();
    let mut previous = HashMap::new();
    let mut sample = || {
        let output = ctx.run(Default::default(), |_| {});
        let [_, _, masks, _] = measure(&ctx, output, &mut previous);
        masks
    };
    let pixels = |size| ColorImage::filled(size, Color32::WHITE);
    let mut handle = ctx.load_texture("miuix::glyph-mask", pixels([4, 3]), TextureOptions::LINEAR);
    let first = sample();
    assert_eq!(
        (
            first.created,
            first.full,
            first.live,
            first.upload,
            first.bytes
        ),
        (1, 1, 1, 48, 48)
    );
    handle.set_partial([1, 1], pixels([2, 1]), TextureOptions::LINEAR);
    let patch = sample();
    assert_eq!(
        (patch.created, patch.partial, patch.upload, patch.bytes),
        (0, 1, 8, 48)
    );
    handle.set_partial([1, 1], pixels([2, 1]), TextureOptions::LINEAR);
    drop(handle);
    let retired = sample();
    assert_eq!(
        (retired.live, retired.frees, retired.upload, retired.pruned),
        (0, 1, 0, 8)
    );
}

#[test]
#[ignore = "set MIUIX_PICKER_BUDGET_TSV to a new file for 770 headless captures"]
fn picker_dense_budget() -> Result<()> {
    let Some(path) = env::var_os("MIUIX_PICKER_BUDGET_TSV") else {
        return Ok(());
    };
    assert_eq!(SnapshotViewport::README.size, [720, 1563]);
    let mut log = String::from(
        "capture\ttick\tkind\tcreated\tfull\tpartial\tupload_B\tpruned_B\tfrees\tlive\tlive_B\n",
    );
    let mut samples: [[Vec<Counts>; 4]; 2] = Default::default();
    for theme in ["light", "dark"] {
        for case in CASES {
            let manifest = format!("scene\tpage\troute\n{theme}-picker-{case}\t0\tNumberPicker\n");
            let batch = recordings(&manifest, |_| trace(case))?;
            let mut previous = HashMap::new();
            let mut expected = String::from("capture\tselected\n");
            let mut next = 5;
            let readings = play_batch(batch, None, |file, scene| {
                let tick = scene.frame - 1;
                assert_eq!(tick, next);
                next += 1;
                let name = file.strip_suffix(".png").unwrap();
                writeln!(expected, "{name}\t{}", selected(case, tick))?;
                let phase = &mut samples[usize::from(tick != 5)];
                let output = std::mem::take(&mut scene.output);
                assert_eq!(output.pixels_per_point, 1.75);
                for ((kind, group), row) in
                    KINDS
                        .into_iter()
                        .zip(phase)
                        .zip(measure(&scene.ctx, output, &mut previous))
                {
                    writeln!(
                        log,
                        "{name}\t{tick}\t{kind}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                        row.created,
                        row.full,
                        row.partial,
                        row.upload,
                        row.pruned,
                        row.frees,
                        row.live,
                        row.bytes
                    )?;
                    group.push(row);
                }
                Ok(())
            })?;
            assert_eq!(readings.as_deref(), Some(expected.as_str()));
        }
    }
    if !samples[0][1..=2].iter().flatten().any(|row| row.live > 0) {
        return Err("No text atlas or glyph masks observed. Check platform and fonts.".into());
    }
    println!(
        "PICKER1 phase kind frames created full partial upload_B p95_B max_B pruned_B frees peak_live peak_live_B"
    );
    for ((phase, n), groups) in [("cold", 10usize), ("warm", 760)].into_iter().zip(samples) {
        for (kind, mut rows) in KINDS.into_iter().zip(groups) {
            assert_eq!(rows.len(), n);
            rows.sort_unstable_by_key(|row| row.upload);
            let sum = |f: fn(&Counts) -> usize| rows.iter().map(f).sum::<usize>();
            let peak = |f: fn(&Counts) -> usize| rows.iter().map(f).max().unwrap();
            println!(
                "PICKER1 {phase} {kind} {n} {} {} {} {} {} {} {} {} {} {}",
                sum(|r| r.created),
                sum(|r| r.full),
                sum(|r| r.partial),
                sum(|r| r.upload),
                rows[(n * 95).div_ceil(100) - 1].upload,
                peak(|r| r.upload),
                sum(|r| r.pruned),
                sum(|r| r.frees),
                peak(|r| r.live),
                peak(|r| r.bytes)
            );
        }
    }
    fs::File::create_new(path)?.write_all(log.as_bytes())?;
    Ok(())
}
