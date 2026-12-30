// SPDX-License-Identifier: GPL-3.0-only
//! Play recorded Compose pointer events without setting the page or pager.
//! Timestamps and coordinates come from GestureProbe.kt. All intermediate
//! frames go through the same input, layout, animation and output pipeline.

use super::{Event, Gpu, Path, PointerButton, Result, Scene, SnapshotViewport};
use egui::{FullOutput, MouseWheelUnit, Shape, pos2, vec2};
use miuix::typography::MeshLabels;
use std::fmt::Write;

mod controls;
mod touch;
mod wheel_clock;
pub(crate) use controls::replay_controls;
pub(crate) use touch::replay_touch;
pub(crate) use wheel_clock::replay_wheel_clock;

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
    parse_timed(input, None)
}

fn parse_timed(input: &str, clock: Option<&[u64]>) -> Result<Vec<Frame>> {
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
        let ns = match clock {
            Some(times) => *times.get(index).ok_or("Missing recorded frame time")?,
            None => (index as u64 * 1_000_000_000 + 30) / 60,
        };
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
            ["event", _, time, "Commit", text, "0", "0", "0"]
                if time.parse::<u64>()? == ns / 1_000_000 =>
            {
                let ch = text
                    .parse::<char>()
                    .map_err(|_| "Expected a single committed scalar")?;
                if ch.is_control() {
                    return Err("Control character in a commit".into());
                }
                frame
                    .events
                    .push(Event::Ime(egui::ImeEvent::Commit(ch.to_string())));
            }
            ["event", _, time, "Backspace", "0", "0", "0", "0"]
                if time.parse::<u64>()? == ns / 1_000_000 =>
            {
                frame.events.extend([true, false].map(|pressed| Event::Key {
                    key: egui::Key::Backspace,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }));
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

// Measure the final painted heading, not the scroll state queued for the
// next layout. Each renderer's displacement is relative to its idle frame,
// so different font bearings do not become apparent list movement.
fn body_top(output: &FullOutput, labels: &MeshLabels) -> Result<i32> {
    const ANCHOR: &str = "Basic Component";
    let mut matches = output.shapes.iter().filter_map(|s| {
        let bounds = match &s.shape {
            Shape::Text(t) if t.galley.text() == ANCHOR => t.visual_bounding_rect(),
            Shape::Mesh(m) if labels.get(m)?.text() == ANCHOR => m.calc_bounds(),
            _ => return None,
        };
        s.clip_rect
            .contains(bounds.center())
            .then_some(bounds.top())
    });
    let top = matches
        .next()
        .ok_or("Missing visible Basic Component heading")?;
    if matches.next().is_some() || !top.is_finite() {
        return Err("Invalid or ambiguous Basic Component heading".into());
    }
    Ok((top * output.pixels_per_point).round() as i32)
}

// Isolated from the recorded capture schedule and the official frame log.
fn scroll_image(folder: Option<&Path>, stem: &str, frame: usize) -> Option<std::path::PathBuf> {
    let folder = folder?;
    (stem.ends_with("-scroll") && matches!(frame, 5 | 6 | 70 | 71))
        .then(|| folder.join(format!("{stem}-{frame}.png")))
}

pub(crate) fn replay(source: &Path, dest: &Path) -> Result<()> {
    std::fs::create_dir_all(dest)?;
    if source.canonicalize()? == dest.canonicalize()? {
        return Err("Keep the original traces separate from the replay".into());
    }
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    let mut log = String::from("name\tframe\tpage\tposition\n");
    // Older input sets have only the sparse captures. Never mix them with
    // measurements taken against a different reference.
    let mut timeline = source
        .join("timeline.tsv")
        .try_exists()?
        .then(|| String::from("scene\tframe\tpage\tposition\tbodyTopPx\n"));
    let scroll_images =
        std::env::var_os("MIUIX_SCROLL_IMAGES").map(|dir| Path::new(&dir).join("rust"));
    if let Some(dir) = &scroll_images {
        if !dir.is_absolute() || timeline.is_none() {
            return Err("Scroll diagnostics require an absolute path and a source timeline".into());
        }
        // Never mix prior captures into a new diagnostic run.
        std::fs::create_dir(dir)?;
    }
    for (theme, dark) in [("light", false), ("dark", true)] {
        for kind in ["glass", "original", "docked"] {
            for suffix in ["", "-hold", "-drag", "-scroll"] {
                let stem = format!("{theme}-{kind}{suffix}");
                let events = std::fs::read_to_string(source.join(format!("{stem}.tsv")))?;
                let mut scene = Scene::with_insets(dark, kind, false)?;
                gpu.generation.install(&scene.ctx);
                for (i, frame) in parse(&events)?.into_iter().enumerate() {
                    let top = if timeline.is_some() && suffix == "-scroll" && i >= 3 {
                        let ((), labels) = MeshLabels::capture(|| scene.advance(frame.events));
                        let y = body_top(&scene.output, &labels)
                            .map_err(|e| format!("{stem} frame {i}: {e}"))?;
                        y.to_string()
                    } else {
                        scene.advance(frame.events);
                        String::new()
                    };
                    let demo = scene.gallery.demo.as_ref().unwrap();
                    let page = super::super::LABELS[demo.page];
                    let position = demo.pager.position();
                    if let Some(rows) = &mut timeline
                        && i >= 3
                    {
                        writeln!(rows, "{stem}\t{i}\t{page}\t{position}\t{top}")?;
                    }
                    let image = if let Some(stage) = frame.capture {
                        let name = format!("{stem}-{stage}");
                        writeln!(log, "{name}\t{i}\t{page}\t{position}")?;
                        Some(dest.join(format!("{name}.png")))
                    } else {
                        scroll_image(scroll_images.as_deref(), &stem, i)
                    };
                    if let Some(path) = image {
                        gpu.snapshot(
                            &path,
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
    if let Some(rows) = timeline {
        std::fs::write(dest.join("timeline.tsv"), rows)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_touch_release_uses_the_finger_velocity_and_a_held_finger_stops() -> Result<()> {
        use egui::{TouchDeviceId, TouchId, TouchPhase};
        let SnapshotViewport { size, density } = SnapshotViewport::README;
        let mut coasts = vec![];
        // Exercise the whole desktop input path. Longer traces and exact
        // pixel anchors live in tools/compose-reference/touch_fling.py.
        for (moves, pause) in [(12usize, 0), (9, 0), (12, 6)] {
            let mut scene = Scene::with_insets(true, "glass", false)?;
            let mut input = crate::events::Input::default();
            let mut positions = Vec::new();
            let up = 4 + moves + pause + 1;
            for i in 0..=up + 90 {
                let phase = match i {
                    4 => Some(TouchPhase::Start),
                    n if (5..=4 + moves).contains(&n) => Some(TouchPhase::Move),
                    n if n == up => Some(TouchPhase::End),
                    _ => None,
                };
                if let Some(phase) = phase {
                    let dy = 108. * (i - 4).min(moves) as f32 / moves as f32;
                    let at = pos2(size[0] as f32 * 0.5, size[1] as f32 * 0.45 - dy) / density;
                    assert!(input.touch(TouchDeviceId(1), TouchId(1), phase, at, None));
                }
                let raw = input.take(size, density, i as f64 / 60.);
                let ((), labels) = MeshLabels::capture(|| scene.advance(raw.events));
                if i >= 3 {
                    let demo = scene.gallery.demo.as_ref().unwrap();
                    assert_eq!(demo.page, 0);
                    assert_eq!(demo.pager.position(), 0.);
                    positions.push(body_top(&scene.output, &labels)?);
                }
            }
            let idle = positions[0];
            let final_y = *positions.last().unwrap();
            assert!(positions[up - 3] < idle);
            assert!(
                positions[positions.len() - 10..]
                    .iter()
                    .all(|v| *v == final_y)
            );
            coasts.push(positions[up - 3] - final_y);
        }
        // The reference coasts by 45 and 74 pixels. Allow for the
        // font-dependent alignment of both measured endpoints.
        assert!(
            (coasts[0] - 45).abs() <= 1 && (coasts[1] - 74).abs() <= 1,
            "{coasts:?}"
        );
        assert_eq!(coasts[2], 0, "{coasts:?}");
        Ok(())
    }

    #[test]
    fn optional_scroll_images_only_use_intermediate_frames() -> Result<()> {
        let dir = Path::new("diagnostic");
        let stem = "dark-glass-scroll";
        let frames = parse(concat!(
            "capture\t3\t50000000\tidle\n",
            "capture\t4\t66666667\twheel\n",
            "capture\t9\t150000000\tearly\n",
            "capture\t16\t266666667\tmiddle\n",
            "capture\t64\t1066666667\tsettled\n",
            "capture\t125\t2083333333\trestored\n"
        ))?;
        let mut extra = Vec::new();
        for (i, frame) in frames.iter().enumerate() {
            assert!(scroll_image(None, stem, i).is_none());
            for other in ["light-glass", "light-original-drag", "dark-docked-hold"] {
                assert!(scroll_image(Some(dir), other, i).is_none());
            }
            if let Some(path) = scroll_image(Some(dir), stem, i) {
                assert!(frame.capture.is_none());
                assert_eq!(path, dir.join(format!("{stem}-{i}.png")));
                extra.push(i);
            }
        }
        assert_eq!(extra, [5, 6, 70, 71]);
        Ok(())
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn desktop_wheel_tracks_the_rendered_heading_on_both_passes() -> Result<()> {
        let mut scene = Scene::with_insets(false, "glass", false)?;
        let mut measured = Vec::new();
        let mut origin = None;
        for index in 0..=72 {
            let events = if matches!(index, 4 | 65) {
                vec![
                    Event::PointerMoved(pos2(246.86, 446.57)),
                    Event::MouseWheel {
                        unit: MouseWheelUnit::Line,
                        delta: vec2(0., if index == 4 { -3. } else { 3. }),
                        modifiers: egui::Modifiers::NONE,
                    },
                ]
            } else {
                Vec::new()
            };
            let ((), labels) = MeshLabels::capture(|| scene.advance(events));
            if matches!(index, 3..=11 | 65..=72) {
                let current = body_top(&scene.output, &labels)?;
                let initial = *origin.get_or_insert(current);
                if index != 3 {
                    measured.push(initial - current);
                }
            }
        }
        assert_eq!(measured.len(), 16);
        assert_eq!(measured[0], 0);
        assert!(measured[..7].windows(2).all(|p| p[1] > p[0]));
        assert_eq!(measured[6], measured[7]);
        // With the glass padding applied on the next layout pass the title
        // reaches its initial position on frame 72 in the 60 Hz reference.
        assert!(
            measured[7..].windows(2).all(|p| p[1] < p[0]),
            "{measured:?}"
        );
        assert_eq!(measured[15], 0);
        // These exact pixels are the MiSans reference. Other fonts can
        // change the height of the large title and the baseline phase.
        if std::env::var_os("MIUIX_FONT").is_none()
            && Path::new("C:/Windows/Fonts/MiSans-Medium.ttf").is_file()
        {
            assert_eq!(
                measured,
                [
                    0, 11, 48, 111, 149, 186, 223, 223, 213, 175, 138, 101, 74, 63, 26, 0
                ]
            );
        }
        Ok(())
    }

    #[test]
    fn scroll_anchor_measures_paint_and_rejects_missing_or_ambiguous_headings() -> Result<()> {
        let ctx = egui::Context::default();
        let draw = |positions: &[f32]| {
            let output = ctx.run(Default::default(), |ctx| {
                let painter = ctx.layer_painter(egui::LayerId::background());
                for &y in positions {
                    painter.text(
                        pos2(30., y),
                        egui::Align2::LEFT_TOP,
                        "Basic Component",
                        egui::FontId::default(),
                        egui::Color32::WHITE,
                    );
                }
            });
            body_top(&output, &MeshLabels::default())
        };
        assert_eq!(draw(&[170.])? - draw(&[140.])?, 30);
        assert!(draw(&[]).is_err());
        assert!(draw(&[170., 140.]).is_err());
        Ok(())
    }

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
    fn committed_scalars_and_backspace_preserve_the_clock_and_event_order() -> Result<()> {
        let frames = parse(concat!(
            "capture\t0\t0\tidle\n",
            "event\t1\t16\tCommit\t米\t0\t0\t0\n",
            "event\t3\t50\tBackspace\t0\t0\t0\t0\n",
        ))?;
        assert!(matches!(frames[1].events.as_slice(),
            [Event::Ime(egui::ImeEvent::Commit(value))] if value == "米"));
        assert!(frames[2].events.is_empty());
        assert!(matches!(
            frames[3].events.as_slice(),
            [
                Event::Key {
                    key: egui::Key::Backspace,
                    pressed: true,
                    ..
                },
                Event::Key {
                    key: egui::Key::Backspace,
                    pressed: false,
                    ..
                },
            ]
        ));
        for row in [
            "event\t1\t17\tCommit\t米\t0\t0\t0",
            "event\t1\t16\tCommit\t\t0\t0\t0",
            "event\t1\t16\tCommit\tAB\t0\t0\t0",
            "event\t1\t16\tCommit\t\0\t0\t0\t0",
            "event\t1\t16\tBackspace\t1\t0\t0\t0",
        ] {
            assert!(
                parse(&format!("capture\t0\t0\tidle\n{row}")).is_err(),
                "{row}"
            );
        }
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
