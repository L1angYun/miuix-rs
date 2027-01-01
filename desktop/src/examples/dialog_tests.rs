// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::examples::Examples;
use egui::{
    CentralPanel, Context, Event, Frame, FullOutput, PointerButton, Pos2, RawInput, Rect, Shape,
    vec2,
};

struct Scene {
    ctx: Context,
    examples: Examples,
    size: Vec2,
    output: FullOutput,
    window: bool,
    time: f64,
}

impl Scene {
    fn new() -> Self {
        let mut scene = Self {
            ctx: Context::default(),
            examples: Examples::default(),
            size: vec2(420., 860.),
            output: FullOutput::default(),
            window: false,
            time: 0.,
        };
        miuix::Palette::LIGHT.apply(&scene.ctx);
        scene.ctx.style_mut(|s| s.animation_time = 0.);
        scene.settle();
        scene
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.time += 0.05;
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        self.output = self.ctx.run(raw, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                ui.add_space(60.);
                assert!(self.examples.show(ui, "Dialog").is_none());
            });
        });
        self.window = miuix::take_window_popup(&self.ctx);
    }

    fn settle(&mut self) {
        for _ in 0..4 {
            self.frame(vec![]);
        }
    }

    fn label(&self, text: &str, index: usize) -> Pos2 {
        let mut centers = self
            .output
            .shapes
            .iter()
            .filter_map(|shape| {
                let Shape::Text(label) = &shape.shape else {
                    return None;
                };
                let center = label.visual_bounding_rect().center();
                (label.galley.text() == text && shape.clip_rect.contains(center)).then_some(center)
            })
            .collect::<Vec<_>>();
        centers.sort_by(|a, b| a.y.total_cmp(&b.y));
        *centers
            .get(index)
            .unwrap_or_else(|| panic!("Missing {text:?} at index {index}"))
    }

    fn click(&mut self, label: &str, index: usize) {
        let pos = self.label(label, index);
        self.click_at(pos);
    }

    fn click_at(&mut self, pos: Pos2) {
        for pressed in [true, false] {
            self.frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ]);
        }
    }

    fn assert_closed(&mut self) {
        self.settle();
        assert!(!self.examples.dialog.open);
        assert!(self.examples.dialog.active.is_none());
        assert!(self.examples.dialog.pending.is_none());
        assert!(!self.window);
    }
}

fn escape() -> Vec<Event> {
    key(egui::Key::Escape)
}

fn key(key: egui::Key) -> Vec<Event> {
    [true, false]
        .map(|pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Default::default(),
        })
        .into()
}

#[test]
fn immediate_dismissal_returns_keyboard_focus_after_the_example_unmounts() {
    for (kind, window) in [
        (Kind::Standard, false),
        (Kind::Standard, true),
        (Kind::Glass, false),
    ] {
        let mut scene = Scene::new();
        let entry = scene.label(kind.description(window), 0);
        let opener = (0..7)
            .find_map(|_| {
                scene.frame(key(egui::Key::Tab));
                let id = scene.ctx.memory(|m| m.focused())?;
                scene
                    .ctx
                    .read_response(id)?
                    .rect
                    .contains(entry)
                    .then_some(id)
            })
            .expect("the dialog launcher is keyboard accessible");
        for dismissal in ["Confirm", "Escape", "Backdrop"] {
            scene.frame(key(egui::Key::Enter));
            scene.settle();
            assert!(scene.examples.dialog.active == Some((kind, window)));
            assert_eq!(scene.window, window);
            match dismissal {
                "Confirm" => scene.click("Confirm", 0),
                "Escape" => scene.frame(escape()),
                _ => scene.click_at(entry),
            }
            assert!(scene.examples.dialog.active.is_none());
            scene.assert_closed();
            assert_eq!(
                scene.ctx.memory(|m| m.focused()),
                Some(opener),
                "{dismissal} from {}",
                kind.description(window)
            );
        }
    }
}

#[test]
fn dismissing_a_stacked_glass_dialog_only_closes_the_top_layer() {
    let mut scene = Scene::new();
    scene.click("GlassDialog", 0);
    scene.settle();
    scene.click("Show Another Dialog", 0);
    scene.settle();
    assert!(scene.examples.dialog.nested);
    scene.click_at(egui::pos2(30., 80.));
    scene.settle();
    assert!(scene.examples.dialog.open);
    assert!(!scene.examples.dialog.nested);
    scene.frame(escape());
    scene.assert_closed();
}

#[test]
fn overlay_and_window_rows_open_at_the_bottom_or_force_a_centered_dialog() {
    let mut scene = Scene::new();
    for window in [false, true] {
        scene.click(Kind::Standard.description(window), 0);
        scene.settle();
        assert_eq!(scene.window, window);
        let confirm = scene.label("Confirm", 0);
        assert!(confirm.y > scene.size.y * 0.75);
        assert!(scene.label("Cancel", 0).x < confirm.x);
        scene.click("Confirm", 0);
        scene.assert_closed();
        scene.click("Centered Dialog", usize::from(window));
        scene.settle();
        assert_eq!(scene.window, window);
        let y = scene.label("Cancel", 0).y;
        assert!((scene.size.y * 0.5..scene.size.y * 0.7).contains(&y));
        scene.click("Cancel", 0);
        scene.assert_closed();
    }
}

#[test]
fn wide_dialog_reflows_while_open_and_permission_actions_dismiss_both_hosts() {
    for window in [false, true] {
        let mut scene = Scene::new();
        scene.click("Wide Dialog", usize::from(window));
        scene.settle();
        assert_eq!(scene.window, window);
        let once = scene.label("Allow Once", 0);
        assert!((once.x - scene.size.x / 2.).abs() < 4.);
        assert!(once.y < scene.label("Always Allow", 0).y);
        scene.size = vec2(860., 420.);
        scene.settle();
        assert_eq!(scene.window, window);
        assert!(scene.label(WIDE_MESSAGE, 0).x < scene.size.x / 2.);
        let once = scene.label("Allow Once", 0);
        assert!(once.x > scene.size.x / 2.);
        assert!(once.y < scene.label("Deny", 0).y);
        scene.click(if window { "Always Allow" } else { "Deny" }, 0);
        scene.assert_closed();
    }
}

#[test]
fn wide_columns_use_themed_labels_and_center_the_shorter_column_after_reflow() {
    use miuix::typography::{FontWeight, TextStyle};
    let ctx = Context::default();
    let mut fonts = egui::FontDefinitions::default();
    let medium = FontWeight::Medium.family();
    let faces = fonts.families[&egui::FontFamily::Proportional].clone();
    fonts.families.insert(medium.clone(), faces);
    ctx.set_fonts(fonts);

    // Reuse the same widget ids as the summary grows past the buttons and
    // shrinks again. A stale inset would shift the actions on the last pass.
    for tall in [false, true, false] {
        let summary = if tall {
            TextStyle::new(42.).line_height(1.5)
        } else {
            TextStyle::new(16.)
        };
        TextStyles {
            title4: TextStyle::new(22.),
            body1: summary,
            ..TextStyles::default()
        }
        .apply(&ctx);
        let mut out = FullOutput::default();
        for _ in 0..2 {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(510., 700.))),
                ..Default::default()
            };
            out = ctx.run(raw, |ctx| {
                CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, wide_columns);
            });
        }
        let label = |text: &str| {
            out.shapes
                .iter()
                .find_map(|s| {
                    let Shape::Text(t) = &s.shape else {
                        return None;
                    };
                    (t.galley.text() == text).then(|| {
                        (
                            t.galley.rect.translate(t.pos.to_vec2()),
                            t.galley.job.sections[0].format.font_id.clone(),
                        )
                    })
                })
                .unwrap_or_else(|| panic!("missing {text}"))
        };
        let (title, font) = label("Wide Dialog");
        let (message, body) = label(WIDE_MESSAGE);
        assert_eq!(font.family, medium);
        assert_eq!(font.size, 22.);
        assert_eq!(body.size, summary.font_size);
        let labels = title.union(message);
        let actions = label("Allow Once").0.union(label("Deny").0);
        assert_eq!(labels.height() > actions.height(), tall);
        assert!((labels.center().y - actions.center().y).abs() <= 1.);
    }
}

#[test]
fn nested_glass_keeps_the_edited_text_until_the_outer_dialog_finishes() {
    let mut scene = Scene::new();
    scene.click("GlassDialog", 0);
    scene.settle();
    assert!(!scene.window);
    scene.click("Input something...", 0);
    scene.frame(vec![Event::Text("Miuix".into())]);
    assert_eq!(scene.examples.dialog.text, "Miuix");
    let password = scene.label("Password", 0);
    assert!(password.y < scene.label("Show Another Dialog", 0).y);
    scene.click_at(password);
    scene.frame(vec![Event::Text("sample".into())]);
    assert_eq!(scene.examples.dialog.password.text, "sample");
    assert!(!scene.examples.dialog.password.visible);
    let right =
        scene.size.x - GlassDialogDefaults::OUTSIDE_MARGIN.x - GlassDialogDefaults::INSIDE_MARGIN.x;
    scene.click_at(egui::pos2(right - 8. - 20., password.y));
    assert!(scene.examples.dialog.password.visible);
    scene.label("sample", 0);
    scene.click("Show Another Dialog", 0);
    scene.settle();
    assert!(scene.examples.dialog.nested);
    scene.label("Another Glass Dialog", 0);
    // GlassSurface groups the background and strokes in a nested Shape.
    // Inspect the final meshes, as the host renderer does.
    let backdrops = scene
        .ctx
        .tessellate(scene.output.shapes.clone(), scene.output.pixels_per_point)
        .iter()
        .filter(|s| matches!(&s.primitive, egui::epaint::Primitive::Mesh(mesh) if mesh.texture_id == OVERLAY_GLASS))
        .count();
    assert!(
        backdrops >= 2,
        "Both layers should use the captured backdrop"
    );
    scene.click("Close", 0);
    scene.settle();
    assert!(scene.examples.dialog.open);
    assert!(!scene.examples.dialog.nested);
    assert_eq!(scene.examples.dialog.text, "Miuix");
    assert_eq!(scene.examples.dialog.password.text, "sample");
    assert!(scene.examples.dialog.password.visible);
    scene.click("Cancel", 0);
    scene.assert_closed();
    assert!(scene.examples.dialog.text.is_empty());
    assert!(scene.examples.dialog.password.text.is_empty());
    assert!(!scene.examples.dialog.password.visible);
}

#[test]
fn dialog_launcher_release_uses_the_same_clock_with_or_without_a_modal_retry() {
    fn tint(shape: &Shape, point: Pos2) -> Option<u8> {
        if !shape.visual_bounding_rect().contains(point) {
            return None;
        }
        // The outer row is clipped to the card corners and becomes a mesh.
        let alpha = match shape {
            Shape::Path(path) => path.fill.a(),
            Shape::Mesh(mesh) => mesh.vertices.iter().map(|v| v.color.a()).max()?,
            Shape::Vec(group) => return group.iter().find_map(|s| tint(s, point)),
            _ => return None,
        };
        (0 < alpha && alpha < 255).then_some(alpha)
    }

    for kind in [Kind::Standard, Kind::Glass] {
        let sample = |passes: usize| {
            let mut scene = Scene::new();
            scene.ctx.style_mut(|s| s.animation_time = 0.2);
            let row = scene.label(kind.description(false), 0);
            let alpha = |scene: &Scene| {
                scene
                    .output
                    .shapes
                    .iter()
                    .find_map(|s| tint(&s.shape, row))
                    .unwrap()
            };
            scene.click_at(row);
            let outside = egui::pos2(30., 30.);
            scene.frame(vec![Event::PointerMoved(outside)]);
            for _ in 0..20 {
                scene.frame(vec![]);
            }
            let held = alpha(&scene);
            scene
                .ctx
                .options_mut(|o| o.max_passes = passes.try_into().unwrap());
            scene.click_at(outside);
            assert!(!scene.examples.dialog.open);
            scene.frame(vec![]);
            let start = alpha(&scene);
            scene.frame(vec![]);
            (held, start, alpha(&scene))
        };
        let normal = sample(1);
        assert_eq!(normal.0, normal.1);
        assert!(normal.2 < normal.1);
        assert_eq!(sample(2), normal);
    }
}

#[test]
fn window_remains_mounted_during_animated_dismissal() {
    let mut scene = Scene::new();
    scene.ctx.style_mut(|s| s.animation_time = 0.2);
    scene.click(Kind::Standard.description(true), 0);
    for _ in 0..30 {
        scene.frame(vec![]);
    }
    scene.click("Cancel", 0);
    assert!(!scene.examples.dialog.open);
    assert!(scene.examples.dialog.active.is_some());
    scene.frame(vec![]);
    assert!(scene.window);
    for _ in 0..30 {
        scene.frame(vec![]);
    }
    scene.assert_closed();
}

#[test]
fn switching_examples_during_exit_finishes_the_previous_host_first() {
    for window in [true, false] {
        let mut scene = Scene::new();
        let target = scene.label(Kind::Standard.description(!window), 0);
        scene.ctx.style_mut(|s| s.animation_time = 0.2);
        scene.click("Centered Dialog", usize::from(window));
        for _ in 0..20 {
            scene.frame(vec![]);
        }
        scene.click("Cancel", 0);
        assert!(!scene.examples.dialog.open);
        scene.frame(vec![]);
        scene.click_at(target);
        assert!(scene.examples.dialog.pending.is_none());
        assert!(!scene.examples.dialog.open);
        assert!(scene.examples.dialog.active == Some((Kind::Centered, window)));
        // Only a new owner request may queue another dialog during exit.
        scene.examples.dialog.present((Kind::Standard, !window));
        assert!(scene.examples.dialog.pending == Some((Kind::Standard, !window)));
        // The first frame after Cancel sets play time to zero. The two
        // pointer events took 100 ms. At 150 ms the old host is still mounted.
        scene.frame(vec![]);
        assert!(scene.examples.dialog.active == Some((Kind::Centered, window)));
        assert_eq!(scene.window, window);
        // At 200 ms the queued dialog must replace it without a blank frame.
        for _ in 0..20 {
            scene.frame(vec![]);
            assert!(scene.examples.dialog.active == Some((Kind::Standard, !window)));
            assert_eq!(scene.window, !window);
        }
        assert!(scene.examples.dialog.open);
        scene.click("Confirm", 0);
        assert!(!scene.examples.dialog.open);
        // Start the second exit clock before checking its 200 ms bound.
        scene.frame(vec![]);
        assert!(scene.examples.dialog.active == Some((Kind::Standard, !window)));
        assert_eq!(scene.window, !window);
        scene.assert_closed();
    }
}

#[test]
fn reopening_the_same_window_reverses_the_exit_without_unmounting() {
    let mut scene = Scene::new();
    let target = scene.label("Centered Dialog", 1);
    scene.ctx.style_mut(|s| s.animation_time = 0.2);
    scene.click_at(target);
    for _ in 0..20 {
        scene.frame(vec![]);
    }
    scene.frame(escape());
    assert!(!scene.examples.dialog.open);
    scene.frame(vec![]);
    scene.click_at(target);
    assert!(!scene.examples.dialog.open);
    assert!(scene.window);
    assert!(scene.examples.dialog.active == Some((Kind::Centered, true)));
    scene.examples.dialog.present((Kind::Centered, true));
    assert!(scene.examples.dialog.open);
    assert!(scene.examples.dialog.pending.is_none());
    for _ in 0..20 {
        assert!(scene.window);
        scene.frame(vec![]);
    }
    scene.click("Confirm", 0);
    scene.settle();
    scene.assert_closed();
}

#[test]
fn keyboard_can_reopen_the_window_while_the_pointer_scrim_still_blocks_the_row() {
    let mut scene = Scene::new();
    scene.ctx.style_mut(|s| s.animation_time = 0.2);
    let label = scene.label(Kind::Standard.description(true), 0);
    let focused = |scene: &Scene| {
        scene
            .ctx
            .memory(|m| m.focused())
            .and_then(|id| scene.ctx.read_response(id))
            .is_some_and(|row| row.rect.contains(label))
    };
    for _ in 0..7 {
        scene.frame(key(egui::Key::Tab));
        if focused(&scene) {
            break;
        }
    }
    assert!(focused(&scene));
    scene.frame(key(egui::Key::Enter));
    for _ in 0..20 {
        scene.frame(vec![]);
    }
    assert!(scene.window && scene.examples.dialog.open);
    scene.frame(escape());
    scene.frame(vec![]);
    assert!(scene.window && !scene.examples.dialog.open);
    assert!(focused(&scene));
    scene.frame(key(egui::Key::Enter));
    assert!(scene.window && scene.examples.dialog.open);
    assert!(scene.examples.dialog.active == Some((Kind::Standard, true)));
    assert!(scene.examples.dialog.pending.is_none());
}

#[test]
fn nested_window_escape_keeps_the_host_until_both_dialogs_have_finished() {
    let ctx = Context::default();
    miuix::Palette::LIGHT.apply(&ctx);
    ctx.style_mut(|s| s.animation_time = 0.2);
    let (mut parent, mut child) = (true, true);
    let mut frame = |time, events| {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 860.))),
            time: Some(time),
            events,
            ..Default::default()
        };
        let _ = ctx.run(raw, |ctx| {
            Dialog::new("Parent")
                .window(true)
                .allow_dismiss(!child)
                .show_open(ctx, &mut parent, |_| {});
            Dialog::new("Child")
                .window(true)
                .show_open(ctx, &mut child, |_| {});
        });
        (parent, child, miuix::take_window_popup(&ctx))
    };
    frame(0., vec![]);
    assert_eq!(frame(1., vec![]), (true, true, true));
    assert_eq!(frame(1.1, escape()), (true, false, true));
    assert_eq!(frame(1.2, vec![]), (true, false, true));
    assert_eq!(frame(1.5, vec![]), (true, false, true));
    assert_eq!(frame(1.6, escape()), (false, false, true));
    assert_eq!(frame(1.7, vec![]), (false, false, true));
    assert_eq!(frame(2., vec![]), (false, false, false));
}

#[test]
fn dialog_action_pair_reserves_spacing_before_distributing_the_spare_pixel() {
    for glass in [false, true] {
        for (width, scale) in [(594., 1.75), (595., 1.75), (480., 1.25)] {
            let ctx = Context::default();
            miuix::Palette::LIGHT.apply(&ctx);
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width / scale, 140.))),
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&input.viewport_id)
                .unwrap()
                .native_pixels_per_point = Some(scale);
            let frame = ctx.run(input, |ctx| {
                CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| action_pair(ui, glass));
            });
            let panels: Vec<_> = frame
                .shapes
                .iter()
                .filter_map(|s| {
                    let Shape::Path(path) = &s.shape else {
                        return None;
                    };
                    let rect = Rect::from_points(&path.points);
                    Some([rect.left(), rect.right()].map(|x| (x * scale * 2.).round() / 2.))
                })
                .collect();
            let gap = (if glass { 12. } else { 20. }) * scale;
            let first = ((width - gap) / 2.).floor();
            assert_eq!(
                panels,
                [[0., first], [first + gap, width]],
                "glass={glass}, scale={scale}"
            );
        }
    }
}
