// SPDX-License-Identifier: GPL-3.0-only
//! Replay one recorded Home wheel trace at the virtual times consumed by Compose.
//! Never read the reference body positions or synthesize intermediate samples.

use super::{
    Event, Frame, Gpu, MeshLabels, MouseWheelUnit, Path, Result, Scene, SnapshotViewport, body_top,
    parse_timed, vec2,
};
use std::{fmt::Write, fs};

const STEM: &str = "light-glass-scroll";

fn recorded_frames(ns: &str, trace: &str) -> Result<Vec<(u64, Frame)>> {
    let clock = ns
        .lines()
        .take(3602)
        .map(str::parse::<u64>)
        .collect::<std::result::Result<Vec<_>, _>>()?;
    if clock.first() != Some(&0) || clock.len() > 3601 || clock.windows(2).any(|w| w[0] >= w[1]) {
        return Err("Invalid wheel clock".into());
    }
    let frames = parse_timed(trace, Some(&clock))?;
    if frames.len() != clock.len()
        || frames.last().and_then(|f| f.capture.as_deref()) != Some("restored")
        || frames
            .iter()
            .filter_map(|f| f.capture.as_deref())
            .ne(["idle", "wheel", "early", "middle", "settled", "restored"])
    {
        return Err("Wheel clock and capture schedule disagree".into());
    }
    let mut inputs = frames.iter().filter(|f| !f.events.is_empty());
    if !inputs.next().is_some_and(|f| {
        f.capture.as_deref() == Some("wheel")
            && matches!(f.events.as_slice(), [Event::PointerMoved(_), Event::MouseWheel { unit: MouseWheelUnit::Line, delta, .. }] if *delta == vec2(0., -3.))
    }) || !inputs.next().is_some_and(|f| {
        matches!(f.events.as_slice(), [Event::MouseWheel { unit: MouseWheelUnit::Line, delta, .. }] if *delta == vec2(0., 3.))
    }) || inputs.next().is_some() {
        return Err("Expected one forward and one reverse wheel event".into());
    }
    Ok(clock.into_iter().zip(frames).collect())
}

pub(crate) fn replay_wheel_clock(source: &Path, dest: &Path) -> Result<()> {
    if fs::read_to_string(source.join("scene.txt"))?.trim() != STEM {
        return Err("Expected the light glass Home wheel trace".into());
    }
    let frames = recorded_frames(
        &fs::read_to_string(source.join("ns.txt"))?,
        &fs::read_to_string(source.join(format!("{STEM}.tsv")))?,
    )?;
    fs::create_dir(dest)?;
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    let mut scene = Scene::with_insets(false, "glass", false)?;
    gpu.generation.install(&scene.ctx);
    let mut used = String::new();
    let mut log = String::from("name\tframe\tpage\tposition\n");
    let mut rows = String::from("scene\tframe\tpage\tposition\tbodyTopPx\n");
    for (i, (ns, frame)) in frames.into_iter().enumerate() {
        let time = ns as f64 / 1e9;
        let top = if i >= 3 {
            let ((), labels) = MeshLabels::capture(|| scene.advance_at(frame.events, time));
            Some(body_top(&scene.output, &labels).map_err(|e| format!("{STEM} frame {i}: {e}"))?)
        } else {
            scene.advance_at(frame.events, time);
            None
        };
        // Read back the actual egui input after the complete layout, including discard passes.
        let actual = (scene.ctx.input(|state| state.time) * 1e9).round() as u64;
        if actual != ns || scene.frame != i + 1 {
            return Err(format!("Wheel replay clock mismatch at frame {i}").into());
        }
        writeln!(used, "{actual}")?;
        let demo = scene.gallery.demo.as_ref().unwrap();
        let page = super::super::super::LABELS[demo.page];
        let position = demo.pager.position();
        if let Some(y) = top {
            writeln!(rows, "{STEM}\t{i}\t{page}\t{position}\t{y}")?;
        }
        if let Some(stage) = frame.capture {
            let name = format!("{STEM}-{stage}");
            writeln!(log, "{name}\t{i}\t{page}\t{position}")?;
            gpu.snapshot(
                &dest.join(format!("{name}.png")),
                SnapshotViewport::README.size,
                &scene.ctx,
                std::mem::take(&mut scene.output),
            )?;
        }
    }
    fs::write(dest.join("frames.tsv"), log)?;
    fs::write(dest.join("timeline.tsv"), rows)?;
    fs::write(dest.join("ns.txt"), used)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinned_wheel_advances_every_input_frame_at_its_recorded_time() -> Result<()> {
        for tail in [
            [73_611_111, 80_555_556, 87_500_000],
            [70_833_333, 75_000_000, 79_166_667],
        ] {
            let mut scene = Scene::with_insets(false, "glass", false)?;
            let start = [0u64, 16_666_667, 33_333_333, 50_000_000, 66_666_667];
            for (i, ns) in start.into_iter().chain(tail).enumerate() {
                scene.advance_at(vec![], ns as f64 / 1e9);
                assert_eq!(scene.frame, i + 1);
                assert_eq!((scene.ctx.input(|s| s.time) * 1e9).round() as u64, ns);
            }
        }
        Ok(())
    }

    #[test]
    fn uniform_wheel_uses_nanoseconds_for_render_and_truncated_millis_for_input() -> Result<()> {
        // RateProbe's uniform 144 Hz event and capture records.
        let clock = (0u64..=300)
            .map(|i| format!("{}\n", (i * 1_000_000_000 + 72) / 144))
            .collect::<String>();
        let trace = concat!(
            "capture\t11\t76388889\tidle\n",
            "event\t12\t83\tMove\t432.00003\t781.5\t0.0\t0.0\n",
            "event\t12\t83\tScroll\t432.00003\t781.5\t0.0\t3.0\n",
            "capture\t12\t83333333\twheel\n",
            "capture\t24\t166666667\tearly\n",
            "capture\t36\t250000000\tmiddle\n",
            "capture\t155\t1076388889\tsettled\n",
            "event\t156\t1083\tScroll\t432.00003\t781.5\t0.0\t-3.0\n",
            "capture\t300\t2083333333\trestored\n"
        );
        let frames = recorded_frames(&clock, trace)?;
        assert_eq!(frames.len(), 301);
        assert!(frames[13].1.events.is_empty());
        assert_eq!(frames[13].0, 90_277_778);
        assert!(super::super::parse(trace).is_err());
        assert!(recorded_frames(&clock, &trace.replace("\t83\t", "\t84\t")).is_err());
        assert!(
            recorded_frames(&clock, &trace.replace("83333333\twheel", "83333334\twheel")).is_err()
        );
        assert!(recorded_frames(&clock.replace("6944444\n", "0\n"), trace).is_err());
        assert!(recorded_frames(&format!("{clock}2100000000\n"), trace).is_err());
        Ok(())
    }
}
