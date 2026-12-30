// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//! Replay control probes through the desktop gallery. Only the launch page,
//! theme and optional component route come from the scene manifest.

use super::{Frame, Gpu, Path, Result, Scene, SnapshotViewport, parse};
use crate::{demo::Demo, routes::Routes};
use std::{collections::HashSet, fs};

struct Recording<'a> {
    name: &'a str,
    dark: bool,
    page: usize,
    route: &'a str,
    preference: Option<&'static str>,
    frames: Vec<Frame>,
}

// Check the whole batch before creating a GPU or writing any images. Stages
// are alphanumeric (parse), so the final '-' always separates scene and stage.
fn recordings(
    manifest: &str,
    mut read: impl FnMut(&str) -> Result<String>,
) -> Result<Vec<Recording<'_>>> {
    let mut lines = manifest.lines();
    if lines.next() != Some("scene\tpage\troute") {
        return Err("Invalid scenes.tsv header".into());
    }
    let mut names = HashSet::new();
    let mut result = Vec::new();
    for line in lines {
        let mut fields = line.split('\t');
        let (Some(name), Some(page), Some(route), None) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            return Err(format!("Malformed scene: {line:?}").into());
        };
        let Some((theme @ ("light" | "dark"), slug)) = name.split_once('-') else {
            return Err(format!("Invalid scene: {name:?}").into());
        };
        if slug.is_empty()
            || !slug
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            || !names.insert(name)
        {
            return Err(format!("Invalid or duplicate scene: {name:?}").into());
        }
        if !matches!(page.as_bytes(), [b'0'..=b'6']) {
            return Err(format!("{name}: invalid initial page {page:?}").into());
        }
        let preference = match slug {
            "preference-field" => Some("Router"),
            "preference-disabled" => Some("Disabled"),
            _ => None,
        };
        if preference.is_some() && (page != "0" || route != "Preferences") {
            return Err(format!("{name}: expected the Preferences route").into());
        }
        if route != "-" {
            Routes::default().open(route)?;
        }
        let trace = read(name).map_err(|e| format!("{name}.tsv: {e}"))?;
        let frames = parse(&trace).map_err(|e| format!("{name}.tsv: {e}"))?;
        let mut stages = HashSet::new();
        for stage in frames.iter().filter_map(|f| f.capture.as_deref()) {
            if !stages.insert(stage.to_ascii_lowercase()) {
                return Err(format!("{name}: duplicate capture {stage:?}").into());
            }
        }
        result.push(Recording {
            name,
            dark: theme == "dark",
            page: page.parse()?,
            route,
            preference,
            frames,
        });
    }
    if result.is_empty() {
        return Err("No scenes in scenes.tsv".into());
    }
    Ok(result)
}

fn preferences(scene: &mut Scene) -> Result<&mut crate::examples::Examples> {
    scene
        .gallery
        .demo
        .as_mut()
        .and_then(|demo| demo.routes.current_preferences())
        .ok_or_else(|| "Missing Preferences page".into())
}

fn editor(scene: &mut Scene, title: &str) -> Result<egui::Response> {
    let id = preferences(scene)?.preference_field_id(title);
    scene
        .ctx
        .read_response(id)
        .filter(|r| r.interact_rect.is_positive() && r.enabled() == (title != "Disabled"))
        .ok_or_else(|| format!("Missing or unexpected preference editor: {title}").into())
}

impl Recording<'_> {
    fn play(self, mut capture: impl FnMut(&str, &mut Scene) -> Result<()>) -> Result<()> {
        let mut scene = Scene::with_insets(self.dark, "glass", false)?;
        if self.page != 0 {
            scene.gallery.demo = Some(Demo::new(self.page, self.dark, false));
        }
        if self.route != "-" {
            scene
                .gallery
                .demo
                .as_mut()
                .unwrap()
                .routes
                .open(self.route)?;
        }
        let input = self
            .frames
            .iter()
            .flat_map(|frame| &frame.events)
            .find_map(|event| {
                if let egui::Event::Ime(egui::ImeEvent::Commit(text)) = event {
                    Some(text.clone())
                } else {
                    None
                }
            });
        let mut preference_id = None;
        for frame in self.frames {
            if let Some(title) = self.preference {
                // ScrollToIndex("textFieldPreference") in ControlProbe.kt.
                // ScrollArea consumes the request after layout and applies
                // the target on its next pass. No editor is focused here.
                if scene.frame == 3 {
                    preferences(&mut scene)?.preferences_fields = true;
                }
                for event in &frame.events {
                    if let egui::Event::PointerButton { pos, .. } = event
                        && !editor(&mut scene, title)?.interact_rect.contains(*pos)
                    {
                        return Err(
                            format!("{}: pointer missed {title} at {pos:?}", self.name).into()
                        );
                    }
                }
            }
            scene.advance(frame.events);
            if let Some(stage) = frame.capture {
                if let Some(title) = self.preference {
                    let target = editor(&mut scene, title)?;
                    if preference_id
                        .replace(target.id)
                        .is_some_and(|id| id != target.id)
                        || (!target.enabled()
                            && (target.has_focus() || scene.output.platform_output.ime.is_some()))
                        || (matches!(stage.as_str(), "settled" | "filled" | "cleared")
                            && target.has_focus() != target.enabled())
                    {
                        return Err(format!(
                            "{}-{stage}: unexpected editor or focus for {title}",
                            self.name
                        )
                        .into());
                    }
                }
                if let Some(text) = input.as_deref() {
                    let ok = match stage.as_str() {
                        "cleared" if self.name.ends_with("-search-clear") => {
                            scene.output.platform_output.ime.is_none()
                        }
                        "settled" | "filled" | "cleared" => {
                            scene.output.platform_output.ime.is_some()
                        }
                        // Captures consume the preceding interval's output.
                        "typing" => edited(&scene.output.platform_output.events, "", text),
                        "deleting" => edited(&scene.output.platform_output.events, text, ""),
                        _ => true,
                    };
                    if !ok {
                        return Err(format!(
                            "{}-{stage}: missing editor focus or value change",
                            self.name
                        )
                        .into());
                    }
                }
                // GlassPage starts on navigation. A click there can produce
                // a plausible animation without ever invoking an action.
                if self.name.ends_with("-glass-action")
                    && stage == "release"
                    && !move_clicked(&scene.output.platform_output.events)
                {
                    return Err(
                        format!("{}: expected the Move action on release", self.name).into(),
                    );
                }
                capture(&format!("{}-{stage}.png", self.name), &mut scene)?;
            }
        }
        Ok(())
    }
}

fn edited(events: &[egui::output::OutputEvent], before: &str, after: &str) -> bool {
    events.iter().any(|event| {
        matches!(event, egui::output::OutputEvent::ValueChanged(info)
            if info.typ == egui::WidgetType::TextEdit && info.enabled
                && info.prev_text_value.as_deref() == Some(before)
                && info.current_text_value.as_deref() == Some(after))
    })
}

fn move_clicked(events: &[egui::output::OutputEvent]) -> bool {
    events.iter().any(|event| {
        matches!(event,
            egui::output::OutputEvent::Clicked(info)
                if info.typ == egui::WidgetType::Button && info.enabled
                    && info.label.as_deref() == Some("Move")
        )
    })
}

pub(crate) fn replay_controls(source: &Path, dest: &Path) -> Result<()> {
    fs::create_dir_all(dest)?;
    if source.canonicalize()? == dest.canonicalize()? {
        return Err("Keep the original traces separate from the replay".into());
    }
    let manifest = fs::read_to_string(source.join("scenes.tsv"))?;
    let batch = recordings(&manifest, |name| {
        Ok(fs::read_to_string(source.join(format!("{name}.tsv")))?)
    })?;
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    for recording in batch {
        recording.play(|file, scene| {
            gpu.snapshot(
                &dest.join(file),
                SnapshotViewport::README.size,
                &scene.ctx,
                std::mem::take(&mut scene.output),
            )
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDLE: &str = "capture\t3\t50000000\tidle\n";

    #[test]
    fn editor_capture_requires_the_real_enabled_change_in_the_right_direction() {
        use egui::{WidgetInfo, output::OutputEvent};
        let edit = |enabled| WidgetInfo::text_edit(enabled, "", "米", "Search");
        assert!(!edited(
            &[
                OutputEvent::FocusGained(edit(true)),
                OutputEvent::ValueChanged(edit(false)),
            ],
            "",
            "米"
        ));
        let typed = [OutputEvent::ValueChanged(edit(true))];
        assert!(edited(&typed, "", "米"));
        assert!(!edited(&typed, "米", ""));
    }

    #[test]
    fn action_capture_requires_the_enabled_move_button_click() {
        use egui::{WidgetInfo, WidgetType, output::OutputEvent};

        let button = |enabled, name| WidgetInfo::labeled(WidgetType::Button, enabled, name);
        assert!(!move_clicked(&[
            OutputEvent::FocusGained(button(true, "Move")),
            OutputEvent::Clicked(button(false, "Move")),
            OutputEvent::Clicked(button(true, "More")),
            OutputEvent::Clicked(WidgetInfo::selected(
                WidgetType::RadioButton,
                true,
                true,
                "Add"
            )),
        ]));
        assert!(move_clicked(&[OutputEvent::Clicked(button(true, "Move"))]));
    }

    #[test]
    fn picker_replay_keeps_dense_captures_on_input_frames() -> Result<()> {
        use egui::{Event, pos2};
        use std::fmt::Write;

        // Press, drag and release each wheel on the same scene clock.
        let mut trace = String::new();
        for i in 5_u64..=109 {
            let ns = (i * 1_000_000_000 + 30) / 60;
            let pointer = match i {
                6 => Some(("Move", 188, 553)),
                7 => Some(("Press", 188, 553)),
                9 => Some(("Move", 188, 486)),
                10 => Some(("Move", 188, 419)),
                11 => Some(("Move", 188, 352)),
                12 => Some(("Move", 188, 285)),
                13 => Some(("Release", 188, 285)),
                17 => Some(("Move", 532, 277)),
                18 => Some(("Press", 532, 277)),
                20 => Some(("Move", 532, 333)),
                21 => Some(("Move", 532, 396)),
                22 => Some(("Move", 532, 462)),
                23 => Some(("Move", 532, 529)),
                24 => Some(("Release", 532, 529)),
                _ => None,
            };
            if let Some((kind, x, y)) = pointer {
                writeln!(
                    trace,
                    "event\t{i}\t{}\t{kind}\t{x}\t{y}\t0\t0",
                    ns / 1_000_000
                )?;
            }
            let stage = match i {
                5 => "idle".to_owned(),
                109 => "settled".to_owned(),
                _ => format!("t{i}"),
            };
            writeln!(trace, "capture\t{i}\t{ns}\t{stage}")?;
        }
        let mut batch = recordings(
            "scene\tpage\troute\nlight-picker-both\t0\tNumberPicker\n",
            |_| Ok(trace.clone()),
        )?;
        let recording = batch.pop().unwrap();
        let frames = &recording.frames;
        assert_eq!(frames.len(), 110);
        assert!(frames[..5].iter().all(|f| f.capture.is_none()));
        assert!(frames[5..].iter().all(|f| f.capture.is_some()));
        assert_eq!(frames[109].capture.as_deref(), Some("settled"));
        for (index, x, y) in [(12_usize, 188., 285.), (23, 532., 529.)] {
            let stage = format!("t{index}");
            assert_eq!(frames[index].capture.as_deref(), Some(stage.as_str()));
            let point = pos2(x / 1.75, y / 1.75);
            assert!(
                matches!(frames[index].events.as_slice(), [Event::PointerMoved(pos)] if *pos == point)
            );
            assert!(matches!(frames[index + 1].events.as_slice(),
                [Event::PointerButton { pos, pressed: false, .. }] if *pos == point));
        }
        Ok(())
    }

    #[test]
    fn reject_bad_manifest_and_output_collisions_before_rendering() {
        let load = |_: &str| Ok(IDLE.to_owned());
        assert!(recordings("page\tscene\troute\nlight-a\t0\t-", load).is_err());
        for rows in [
            "",
            "light-\t0\t-",
            "dark-A\t0\t-",
            "night-a\t0\t-",
            "light-../a\t0\t-",
            "dark-a\\b\t0\t-",
            "light-a\t7\t-",
            "dark-a\t0\tUnknown",
            "light-a\t0\t-\textra",
            "light-preference-field\t0\tDialog",
            "dark-preference-disabled\t1\tPreferences",
            "dark-a\t0\t-\ndark-a\t2\tSlider",
        ] {
            assert!(
                recordings(&format!("scene\tpage\troute\n{rows}"), load).is_err(),
                "{rows}"
            );
        }
        for stage in ["idle", "Idle", "../elsewhere"] {
            let trace = format!("{IDLE}capture\t4\t66666667\t{stage}");
            assert!(
                recordings("scene\tpage\troute\nlight-a\t0\t-", |_| Ok(trace.clone())).is_err()
            );
        }
        let error = replay_controls(Path::new("."), Path::new("./.")).unwrap_err();
        assert!(error.to_string().contains("separate"));
    }

    #[test]
    fn launch_routes_and_settings_in_independent_scenes() -> Result<()> {
        let batch = recordings(
            "scene\tpage\troute\r\ndark-dialog\t0\tDialog\r\nlight-about-2\t6\t-\r\n",
            |_| Ok(IDLE.to_owned()),
        )?;
        let mut seen = Vec::new();
        for recording in batch {
            recording.play(|file, scene| {
                let demo = scene.gallery.demo.as_ref().unwrap();
                assert!(!demo.readme);
                assert_eq!(scene.output.pixels_per_point, 1.75);
                seen.push((
                    file.to_owned(),
                    scene.theme,
                    demo.page,
                    demo.settings.sub,
                    demo.routes.current_route(),
                ));
                Ok(())
            })?;
        }
        assert_eq!(
            seen,
            [
                (
                    "dark-dialog-idle.png".to_owned(),
                    egui::Theme::Dark,
                    0,
                    0,
                    "Dialog"
                ),
                (
                    "light-about-2-idle.png".to_owned(),
                    egui::Theme::Light,
                    4,
                    2,
                    "Home"
                ),
            ]
        );
        Ok(())
    }

    #[test]
    fn preference_replay_targets_the_recorded_row_and_rejects_its_neighbor() -> Result<()> {
        let scenes = "scene\tpage\troute\nlight-preference-field\t0\tPreferences\ndark-preference-disabled\t0\tPreferences\n";
        let launch = || recordings(scenes, |_| Ok("capture\t8\t133333333\tidle\n".into()));
        let mut points = Vec::new();
        for probe in launch()? {
            let title = probe.preference.unwrap();
            probe.play(|_, scene| {
                let target = editor(scene, title)?;
                let other = editor(scene, "IP address")?;
                assert!(!target.has_focus());
                points.push((target.interact_rect.center(), other.interact_rect.center()));
                Ok(())
            })?;
        }
        for miss in [false, true] {
            for (mut probe, &(target, other)) in launch()?.into_iter().zip(&points) {
                let pos = if miss { other } else { target };
                probe.frames.push(Frame {
                    events: vec![egui::Event::PointerMoved(pos)],
                    ..Default::default()
                });
                for pressed in [true, false] {
                    probe.frames.push(Frame {
                        events: vec![egui::Event::PointerButton {
                            pos,
                            pressed,
                            button: egui::PointerButton::Primary,
                            modifiers: Default::default(),
                        }],
                        capture: None,
                    });
                }
                probe.frames.push(Frame {
                    capture: Some("settled".into()),
                    ..Default::default()
                });
                let result = probe.play(|_, _| Ok(()));
                if miss {
                    assert!(result.unwrap_err().to_string().contains("pointer missed"));
                } else {
                    result?;
                }
            }
        }
        Ok(())
    }

    #[test]
    fn gallery_changes_page_only_after_the_recorded_release() -> Result<()> {
        // First click from the Compose light-glass trace, in physical pixels.
        let trace = concat!(
            "capture\t3\t50000000\tidle\n",
            "event\t4\t66\tMove\t237.5\t1478.5\t0.0\t0.0\n",
            "event\t4\t66\tPress\t237.5\t1478.5\t0.0\t0.0\n",
            "capture\t9\t150000000\tpress\n",
            "event\t10\t166\tMove\t237.5\t1478.5\t0.0\t0.0\n",
            "event\t10\t166\tRelease\t237.5\t1478.5\t0.0\t0.0\n",
            "capture\t10\t166666667\trelease\n",
        );
        let mut batch = recordings("scene\tpage\troute\nlight-click\t0\t-", |_| {
            Ok(trace.to_owned())
        })?;
        let mut samples = Vec::new();
        batch.pop().unwrap().play(|_, scene| {
            samples.push((scene.frame - 1, scene.gallery.demo.as_ref().unwrap().page));
            Ok(())
        })?;
        assert_eq!(samples, [(3, 0), (9, 0), (10, 1)]);
        Ok(())
    }
}
