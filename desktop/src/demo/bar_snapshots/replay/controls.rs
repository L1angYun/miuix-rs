// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//! Replay control probes through the desktop gallery. Only the launch page,
//! theme and optional component route come from the scene manifest.

use super::{Frame, Gpu, MeshLabels, Path, Result, Scene, SnapshotViewport, parse};
use crate::demo::bar_snapshots::section::HomeSection;
use crate::{demo::Demo, routes::Routes};
use std::{collections::HashSet, fmt::Write, fs};

#[derive(Clone, Copy, PartialEq)]
enum SecureList {
    Home,
    Preferences,
}

struct Recording<'a> {
    name: &'a str,
    dark: bool,
    page: usize,
    route: &'a str,
    preference: Option<&'static str>,
    secure: Option<SecureList>,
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
        let secure = match (slug, page, route) {
            ("home-eye", "0", "-") => Some(SecureList::Home),
            ("preference-eye", "0", "Preferences") => Some(SecureList::Preferences),
            ("home-eye" | "preference-eye", _, _) => {
                return Err(format!("{name}: unexpected secure field route").into());
            }
            _ => None,
        };
        if route != "-" {
            Routes::default().open(route)?;
        }
        let trace = read(name).map_err(|e| format!("{name}.tsv: {e}"))?;
        let frames = parse(&trace).map_err(|e| format!("{name}.tsv: {e}"))?;
        if secure.is_some() {
            // Empty editors only. These scenes never inject or inspect text.
            let mut step = 0;
            for (index, frame) in frames.iter().enumerate() {
                for event in &frame.events {
                    if index <= 5
                        || !matches!(
                            (step, event),
                            (0 | 3, egui::Event::PointerMoved(_))
                                | (1 | 4, egui::Event::PointerButton { pressed: true, .. })
                                | (2 | 5, egui::Event::PointerButton { pressed: false, .. })
                        )
                    {
                        return Err(format!("{name}: expected two visibility taps").into());
                    }
                    step += 1;
                }
            }
            if step != 6 {
                return Err(format!("{name}: missing visibility taps").into());
            }
        }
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
            secure,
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
    fn play(
        self,
        generation: Option<&std::sync::Arc<miuix::RenderDevice>>,
        readings: &mut Option<String>,
        mut capture: impl FnMut(&str, &mut Scene) -> Result<()>,
    ) -> Result<()> {
        let mut scene = Scene::with_insets(self.dark, "glass", false)?;
        if let Some(generation) = generation {
            generation.install(&scene.ctx);
        }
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
        let home = (self.secure == Some(SecureList::Home))
            .then(|| HomeSection::measure("SecureTextField"));
        let mut actions = ["Show password", "Hide password"].into_iter();
        for frame in self.frames {
            if scene.frame == 5 {
                if let Some(jump) = &home {
                    jump.scroll()?;
                } else if self.secure == Some(SecureList::Preferences) {
                    preferences(&mut scene)?.preferences_fields = true;
                }
            }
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
            // Events accumulate until the capture, but the IME rectangle is
            // a snapshot. PlatformOutput::append retains a previous Some.
            scene.output.platform_output.ime = None;
            let release = self.secure.is_some()
                && frame.events.iter().any(|event| {
                    matches!(event, egui::Event::PointerButton { pressed: false, .. })
                });
            let before = scene.output.platform_output.events.len();
            let labels = if self.route == "NumberPicker" && frame.capture.is_some() {
                Some(MeshLabels::capture(|| scene.advance(frame.events)).1)
            } else {
                scene.advance(frame.events);
                None
            };
            if release {
                let expected = actions.next().ok_or("Extra visibility tap")?;
                let events = &scene.output.platform_output.events[before..];
                if !events.iter().any(|event| {
                    matches!(event,
                        egui::output::OutputEvent::Clicked(info)
                            if info.typ == egui::WidgetType::Button && info.enabled
                                && info.label.as_deref() == Some(expected)
                    )
                }) {
                    return Err(format!(
                        "{}: missed {expected} on frame {}",
                        self.name,
                        scene.frame - 1
                    )
                    .into());
                }
            }
            if let Some(stage) = frame.capture {
                if let Some(labels) = labels {
                    let value = picker_readout(&scene.output, &labels)
                        .map_err(|e| format!("{}-{stage}: {e}", self.name))?;
                    let table = readings.get_or_insert_with(|| String::from("capture\tselected\n"));
                    writeln!(table, "{}-{stage}\t{value}", self.name)?;
                }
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
                        "aborted" if self.name.ends_with("-glass-search-edit") => {
                            scene.output.platform_output.ime.is_none()
                        }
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
        if self.secure.is_some() && actions.next().is_some() {
            return Err(format!("{}: incomplete visibility cycle", self.name).into());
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

// Like ControlProbe.kt, read the final visible Selected row. During a fling
// the wheel's centered preview can lag behind its committed selection.
fn picker_readout<'a>(output: &'a egui::FullOutput, labels: &'a MeshLabels) -> Result<&'a str> {
    use egui::Shape;

    let mut title = None;
    let mut value = None;
    for item in &output.shapes {
        let (text, bounds) = match &item.shape {
            Shape::Text(t) => (t.galley.text(), t.visual_bounding_rect()),
            Shape::Mesh(m) => {
                let Some(line) = labels.get(m) else { continue };
                (line.text(), m.calc_bounds())
            }
            _ => continue,
        };
        if !item.clip_rect.contains(bounds.center()) {
            continue;
        }
        if text == "Selected" && title.replace(bounds).is_some() {
            return Err("Ambiguous Selected row".into());
        }
        if let Some((hour, minute)) = text.split_once('∶') {
            let valid = |digits: &str, limit: u8| {
                digits.len() == 2
                    && digits.bytes().all(|b| b.is_ascii_digit())
                    && digits.parse::<u8>().is_ok_and(|n| n < limit)
            };
            if valid(hour, 24) && valid(minute, 60) && value.replace((text, bounds)).is_some() {
                return Err("Ambiguous NumberPicker time".into());
            }
        }
    }
    let title = title.ok_or("Missing Selected row")?;
    let (text, bounds) = value.ok_or("Missing HH∶mm NumberPicker time")?;
    if bounds.top() >= title.bottom() || bounds.bottom() <= title.top() {
        return Err("NumberPicker time outside Selected row".into());
    }
    Ok(text)
}

fn play_batch(
    batch: Vec<Recording<'_>>,
    generation: Option<&std::sync::Arc<miuix::RenderDevice>>,
    mut snapshot: impl FnMut(&str, &mut Scene) -> Result<()>,
) -> Result<Option<String>> {
    let mut readings = None;
    for recording in batch {
        recording.play(generation, &mut readings, &mut snapshot)?;
    }
    Ok(readings)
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
    let generation = gpu.generation.clone();
    let readings = play_batch(batch, Some(&generation), |file, scene| {
        gpu.snapshot(
            &dest.join(file),
            SnapshotViewport::README.size,
            &scene.ctx,
            std::mem::take(&mut scene.output),
        )
    })?;
    if let Some(table) = readings {
        fs::write(dest.join("picker-values.tsv"), table)?;
    }
    Ok(())
}

#[cfg(test)]
mod picker_budget;

#[cfg(test)]
mod tests {
    use super::*;

    const IDLE: &str = "capture\t3\t50000000\tidle\n";

    #[test]
    fn keyed_password_replay_hits_both_live_actions_and_rejects_neighbor_rows() -> Result<()> {
        // ControlAnchors.kt on 132b6d35, at README density. The production
        // replay receives all pointer positions from the trace, never this test.
        for (slug, route, target, miss) in [
            ("home-eye", "-", 410, 294),
            ("preference-eye", "Preferences", 941, 1039),
        ] {
            let manifest = format!("scene\tpage\troute\nlight-{slug}\t0\t{route}\n");
            for y in [target, miss] {
                let trace = format!(
                    "capture\t53\t883333333\tidle\n\
                     event\t54\t900\tMove\t650\t{y}\t0\t0\n\
                     event\t55\t916\tPress\t650\t{y}\t0\t0\n\
                     event\t57\t950\tRelease\t650\t{y}\t0\t0\n\
                     capture\t105\t1750000000\tshown\n\
                     event\t106\t1766\tMove\t650\t{y}\t0\t0\n\
                     event\t107\t1783\tPress\t650\t{y}\t0\t0\n\
                     event\t109\t1816\tRelease\t650\t{y}\t0\t0\n\
                     capture\t157\t2616666667\trestored\n"
                );
                let batch = recordings(&manifest, |_| Ok(trace.clone()))?;
                let mut at = vec![];
                let result = play_batch(batch, None, |_, scene| {
                    at.push(scene.frame - 1);
                    scene.output = Default::default();
                    Ok(())
                });
                if y == target {
                    result?;
                    assert_eq!(at, [53, 105, 157]);
                } else {
                    assert!(
                        result
                            .unwrap_err()
                            .to_string()
                            .contains("missed Show password")
                    );
                }
                assert!(crate::demo::bar_snapshots::section::offset().is_none());
            }
        }
        Ok(())
    }

    #[test]
    fn secure_list_routes_and_input_are_validated_before_replay() {
        for (slug, route, message) in [
            ("home-eye", "Preferences", "unexpected secure field route"),
            ("preference-eye", "-", "unexpected secure field route"),
            ("home-eye", "-", "expected two visibility taps"),
        ] {
            let manifest = format!("scene\tpage\troute\ndark-{slug}\t0\t{route}\n");
            let result = recordings(&manifest, |_| {
                Ok(format!("{IDLE}event\t6\t100\tCommit\tx\t0\t0\t0\n"))
            });
            assert!(result.err().unwrap().to_string().contains(message));
        }
    }

    #[test]
    fn drag_off_cancel_keeps_the_query_but_not_a_stale_ime_rectangle() -> Result<()> {
        let trace = concat!(
            "event\t6\t100\tMove\t570\t59\t0\t0\n",
            "event\t7\t116\tPress\t570\t59\t0\t0\n",
            "event\t9\t150\tRelease\t570\t59\t0\t0\n",
            "capture\t57\t950000000\tsettled\n",
            "event\t59\t983\tCommit\t米\t0\t0\t0\n",
            "capture\t62\t1033333333\ttyping\n",
            "event\t66\t1100\tMove\t661\t46\t0\t0\n",
            "event\t67\t1116\tPress\t661\t46\t0\t0\n",
            "event\t68\t1133\tMove\t661\t256\t0\t0\n",
            "event\t69\t1150\tRelease\t661\t256\t0\t0\n",
            "capture\t95\t1583333333\taborted\n",
            "event\t96\t1600\tMove\t556\t46\t0\t0\n",
            "event\t97\t1616\tPress\t556\t46\t0\t0\n",
            "event\t99\t1650\tRelease\t556\t46\t0\t0\n",
            "capture\t102\t1700000000\tdeleting\n",
            "capture\t135\t2250000000\tcleared\n",
        );
        let batch = recordings(
            "scene\tpage\troute\nlight-glass-search-edit\t0\tGlass Component\n",
            |_| Ok(trace.to_owned()),
        )?;
        let mut captures = 0;
        play_batch(batch, None, |_, scene| {
            captures += 1;
            scene.output = Default::default();
            Ok(())
        })?;
        assert_eq!(captures, 5);
        Ok(())
    }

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
    fn picker_readout_requires_one_visible_time_on_the_selected_row() -> Result<()> {
        use egui::{Align2, Color32, Context, FontId, LayerId, pos2};

        let ctx = Context::default();
        let read = |entries: &[(&str, f32)]| {
            let output = ctx.run(Default::default(), |ctx| {
                let painter = ctx
                    .layer_painter(LayerId::background())
                    .with_clip_rect(egui::Rect::from_min_max(pos2(0., 0.), pos2(300., 240.)));
                for &(text, y) in entries {
                    let x = if text == "Selected" { 10. } else { 180. };
                    painter.text(
                        pos2(x, y),
                        Align2::LEFT_TOP,
                        text,
                        FontId::default(),
                        Color32::WHITE,
                    );
                }
            });
            picker_readout(&output, &MeshLabels::default()).map(str::to_owned)
        };
        let title = ("Selected", 100.);
        let time = ("23∶59", 100.);
        assert_eq!(read(&[time, title, ("00∶00", -50.)])?, time.0);
        assert!(read(&[time]).is_err());
        assert!(read(&[title]).is_err());
        assert!(read(&[title, time, time]).is_err());
        assert!(read(&[title, title, time]).is_err());
        assert!(read(&[title, (time.0, 170.)]).is_err());
        for bad in ["7∶05", "23:59", "24∶00", "00∶60", "+1∶00", "∶"] {
            assert!(read(&[title, (bad, 100.)]).is_err(), "{bad}");
        }
        Ok(())
    }

    #[test]
    fn picker_replay_keeps_dense_captures_on_input_frames() -> Result<()> {
        use egui::{Event, pos2};

        let mut batch = recordings(
            "scene\tpage\troute\nlight-picker-both\t0\tNumberPicker\n",
            |_| picker_budget::trace("both"),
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
        let mut captured = Vec::new();
        let mut hours = HashSet::new();
        let mut minutes = HashSet::new();
        let table = play_batch(vec![recording], None, |file, scene| {
            let output = std::mem::take(&mut scene.output);
            let mut hour = None;
            let mut minute = None;
            // Independent wheel announcements in the same captured frame.
            // Do not prescribe a velocity-dependent release target.
            for event in output.platform_output.events {
                let info = event.widget_info();
                if info.typ != egui::WidgetType::Slider {
                    continue;
                }
                let Some((label, range)) = info.label.as_deref().and_then(|s| s.split_once(", "))
                else {
                    continue;
                };
                match range {
                    "0 - 23" => {
                        hours.insert(label.to_owned());
                        hour = Some(label.to_owned());
                    }
                    "0 - 59" => {
                        minutes.insert(label.to_owned());
                        minute = Some(label.to_owned());
                    }
                    _ => continue,
                }
                assert_eq!(info.value, Some(label.parse::<f64>()?));
            }
            captured.push((file.to_owned(), scene.frame - 1, hour, minute));
            Ok(())
        })?
        .expect("time readouts");
        assert_eq!(captured.len(), 105);
        assert!(hours.len() > 1 && minutes.len() > 1);
        let mut lines = table.lines();
        assert_eq!(lines.next(), Some("capture\tselected"));
        for (index, (file, frame, hour, minute)) in captured.iter().enumerate() {
            assert_eq!(*frame, index + 5);
            let (key, value) = lines.next().unwrap().split_once('\t').unwrap();
            assert_eq!(key, file.strip_suffix(".png").unwrap());
            let (h, m) = value.split_once('∶').unwrap();
            if let Some(label) = hour {
                assert_eq!(label, h, "{key}");
            }
            if let Some(label) = minute {
                assert_eq!(label, m, "{key}");
            }
        }
        assert_eq!(lines.next(), None);
        Ok(())
    }

    #[test]
    fn mixed_replay_records_only_picker_routes_in_capture_order() -> Result<()> {
        let batch = recordings(
            "scene\tpage\troute\nlight-picker-title\t0\t-\ndark-clock\t0\tNumberPicker\nlight-clock\t0\tNumberPicker\n",
            |_| Ok(IDLE.to_owned()),
        )?;
        let mut count = 0;
        let table = play_batch(batch, None, |_, _| {
            count += 1;
            Ok(())
        })?;
        assert_eq!(count, 3);
        let table = table.unwrap();
        let mut lines = table.lines();
        assert_eq!(lines.next(), Some("capture\tselected"));
        let (dark, first) = lines.next().unwrap().split_once('\t').unwrap();
        let (light, second) = lines.next().unwrap().split_once('\t').unwrap();
        assert_eq!((dark, light), ("dark-clock-idle", "light-clock-idle"));
        assert_eq!(first, second);
        assert_eq!(lines.next(), None);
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
        let table = play_batch(batch, None, |file, scene| {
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
        assert!(table.is_none());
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
            probe.play(None, &mut None, |_, scene| {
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
                let result = probe.play(None, &mut None, |_, _| Ok(()));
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
        batch.pop().unwrap().play(None, &mut None, |_, scene| {
            samples.push((scene.frame - 1, scene.gallery.demo.as_ref().unwrap().page));
            Ok(())
        })?;
        assert_eq!(samples, [(3, 0), (9, 0), (10, 1)]);
        Ok(())
    }
}
