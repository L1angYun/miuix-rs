// SPDX-License-Identifier: GPL-3.0-only
//! Play recorded Compose pointer events without setting the page or pager.
//! Timestamps and coordinates come from GestureProbe.kt. All intermediate
//! frames go through the same input, layout, animation and output pipeline.

use super::{Event, Gpu, Path, PointerButton, Result, Scene, SnapshotViewport};
use egui::{MouseWheelUnit, pos2, vec2};
use std::fmt::Write;

#[derive(Default)]
struct Frame {
    events: Vec<Event>,
    capture: Option<String>,
}

fn number(s: &str) -> Result<f32> {
    let value = s.parse::<f32>()?;
    if !value.is_finite() {
        return Err("Invalid recorded coordinate".into());
    }
    Ok(value)
}

fn parse(input: &str) -> Result<Vec<Frame>> {
    let mut frames = Vec::new();
    let scale = SnapshotViewport::README.density;
    for line in input.lines() {
        let fields: Vec<_> = line.split('\t').collect();
        if !matches!(fields.first(), Some(&"event" | &"capture")) {
            continue;
        }
        let index: usize = fields.get(1).ok_or("Missing frame")?.parse()?;
        if index > 3600 {
            return Err("Invalid frame number".into());
        }
        if frames.len() <= index {
            frames.resize_with(index + 1, Frame::default);
        }
        let frame = &mut frames[index];
        let ns = (index as u64 * 1_000_000_000 + 30) / 60;
        match fields.as_slice() {
            ["capture", _, time, stage] if time.parse::<u64>()? == ns => {
                if stage.is_empty()
                    || !stage.bytes().all(|b| b.is_ascii_alphanumeric())
                    || frame.capture.is_some()
                {
                    return Err("Invalid stage".into());
                }
                frame.capture = Some(stage.to_string());
            }
            ["event", _, time, kind, x, y, dx, dy] if time.parse::<u64>()? == ns / 1_000_000 => {
                let pos = pos2(number(x)? / scale, number(y)? / scale);
                let event = match *kind {
                    "Move" => Event::PointerMoved(pos),
                    "Press" | "Release" => Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: *kind == "Press",
                        modifiers: Default::default(),
                    },
                    "Exit" => Event::PointerGone,
                    // Compose's positive wheel delta moves the viewport down.
                    "Scroll" => Event::MouseWheel {
                        unit: MouseWheelUnit::Line,
                        delta: vec2(-number(dx)?, -number(dy)?),
                        modifiers: Default::default(),
                    },
                    _ => return Err(format!("Unknown event {kind}").into()),
                };
                frame.events.push(event);
            }
            _ => return Err(format!("Malformed record or wrong time at frame {index}").into()),
        }
    }
    if !frames.iter().any(|f| f.capture.is_some()) {
        return Err("No captures in trace".into());
    }
    Ok(frames)
}

pub(crate) fn replay(source: &Path, dest: &Path) -> Result<()> {
    std::fs::create_dir_all(dest)?;
    if source.canonicalize()? == dest.canonicalize()? {
        return Err("Keep the original traces separate from the replay".into());
    }
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    let mut log = String::from("name\tframe\tpage\tposition\n");
    for (theme, dark) in [("light", false), ("dark", true)] {
        for kind in ["glass", "original", "docked"] {
            for suffix in ["", "-hold", "-drag", "-scroll"] {
                let stem = format!("{theme}-{kind}{suffix}");
                let events = std::fs::read_to_string(source.join(format!("{stem}.tsv")))?;
                let mut scene = Scene::with_insets(dark, kind, false)?;
                for (i, frame) in parse(&events)?.into_iter().enumerate() {
                    scene.advance(frame.events);
                    if let Some(stage) = frame.capture {
                        let name = format!("{stem}-{stage}");
                        let demo = scene.gallery.demo.as_ref().unwrap();
                        writeln!(
                            log,
                            "{name}\t{i}\t{}\t{}",
                            super::super::LABELS[demo.page],
                            demo.pager.position()
                        )?;
                        gpu.snapshot(
                            &dest.join(format!("{name}.png")),
                            SnapshotViewport::README.size,
                            &scene.ctx,
                            std::mem::take(&mut scene.output),
                        )?;
                    }
                }
            }
        }
    }
    std::fs::write(dest.join("frames.tsv"), log)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserve_original_event_order_and_intervening_empty_frames() -> Result<()> {
        let frames = parse(concat!(
            "event\t4\t66\tMove\t237.5\t1478.5\t0.0\t0.0\n",
            "event\t4\t66\tPress\t237.5\t1478.5\t0.0\t0.0\n",
            "capture\t9\t150000000\tpress\n",
            "selected\t9\tpress\tHome\n",
            "event\t10\t166\tScroll\t432.0\t781.5\t0.0\t3.0\n"
        ))?;
        assert_eq!(frames.len(), 11);
        assert!(frames[3].events.is_empty());
        assert!(
            matches!(frames[4].events[0], Event::PointerMoved(p) if p==pos2(237.5/1.75,1478.5/1.75))
        );
        assert!(matches!(
            frames[4].events[1],
            Event::PointerButton { pressed: true, .. }
        ));
        assert_eq!(frames[9].capture.as_deref(), Some("press"));
        assert!(matches!(frames[10].events[0], Event::MouseWheel {delta,..} if delta.y==-3.0));
        Ok(())
    }

    #[test]
    fn reject_wrong_clock_unsafe_filename_and_nonfinite_coordinates() {
        for trace in [
            "capture\t3\t50000001\tidle",
            "capture\t1\t16666667\t../invalid",
            "capture\t0\t0\tstart\nevent\t1\t16\tMove\tNaN\t0\t0\t0",
            "capture\t4000\t0\tunknown",
            "selected\t0\tidle\tHome",
        ] {
            assert!(parse(trace).is_err(), "{trace}");
        }
    }
}
