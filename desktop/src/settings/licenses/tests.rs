// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{
    CentralPanel, Context, Event, FullOutput, OutputCommand, PointerButton, Pos2, RawInput, Shape,
};
use std::collections::HashSet;

#[test]
fn locked_registry_packages_keep_versions_roles_and_declared_expressions() {
    let lock = include_str!("../../../../Cargo.lock").replace("\r\n", "\n");
    let mut seen = HashSet::new();
    for lib in LIBRARIES.iter().flatten() {
        assert!(seen.insert((lib.name, lib.version)));
        assert!(!lib.license.is_empty());
        assert!(listed_crate_url(&format!(
            "https://crates.io/crates/{}/{}",
            lib.name, lib.version
        )));
        assert!(lock.contains(&format!(
            "name = \"{}\"\nversion = \"{}\"\nsource = \"registry+",
            lib.name, lib.version
        )));
    }
    let [normal, both, build] = &*LIBRARIES;
    assert!(normal.iter().any(|l| l.name == "open"));
    assert!(
        normal
            .iter()
            .any(|l| l.name == "egui" && l.license == "MIT OR Apache-2.0")
    );
    assert!(both.iter().any(|l| l.name == "windows-sys"));
    for name in ["tauri-build", "serde_derive"] {
        assert!(build.iter().any(|l| l.name == name));
    }
    assert!(
        !seen
            .iter()
            .any(|(n, _)| matches!(*n, "gtk" | "miuix-ime-win32"))
    );
}

#[derive(Default)]
struct Scene {
    ctx: Context,
    output: FullOutput,
    offset: f32,
    width: f32,
    max_offset: f32,
    message: Option<String>,
    modifiers: Modifiers,
}

impl Scene {
    fn new() -> Self {
        let mut scene = Self {
            width: 410.,
            ..Self::default()
        };
        Palette::LIGHT.apply(&scene.ctx);
        scene.ctx.style_mut(|s| s.animation_time = 0.);
        scene.settle();
        scene
    }

    fn frame(&mut self, events: Vec<Event>) {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(self.width, 620.))),
            time: Some(self.ctx.cumulative_frame_nr() as f64 * 0.1),
            modifiers: self.modifiers,
            events,
            ..Default::default()
        };
        self.output = self.ctx.run(raw, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                let result = ScrollArea::vertical().animated(false).show(ui, show);
                self.message = result.inner;
                self.offset = result.state.offset.y;
                self.max_offset = (result.content_size.y - result.inner_rect.height()).max(0.);
            });
        });
    }

    fn settle(&mut self) {
        for _ in 0..5 {
            self.frame(vec![]);
        }
    }

    fn text(&self, value: &str) -> Rect {
        self.output
            .shapes
            .iter()
            .find_map(|s| {
                if let Shape::Text(t) = &s.shape
                    && t.galley.text() == value
                    && s.clip_rect.intersects(t.visual_bounding_rect())
                {
                    Some(t.visual_bounding_rect())
                } else {
                    None
                }
            })
            .unwrap_or_else(|| panic!("missing {:?}", value.chars().take(30).collect::<String>()))
    }

    fn click(&mut self, value: &str) {
        let pos = self.text(value).center();
        self.frame(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: self.modifiers,
            }]);
        }
    }

    fn key(&mut self, key: Key) {
        self.frame(
            [true, false]
                .map(|pressed| Event::Key {
                    key,
                    pressed,
                    physical_key: None,
                    repeat: false,
                    modifiers: self.modifiers,
                })
                .to_vec(),
        );
    }

    fn assert_opened(&self, lib: &Library) {
        let url = format!("https://crates.io/crates/{}/{}", lib.name, lib.version);
        assert_eq!(self.message, None);
        assert!(matches!(self.output.platform_output.commands.as_slice(),
            [OutputCommand::OpenUrl(link)] if link.url == url && link.new_tab));
    }

    fn assert_copied(&self, lib: &Library) {
        let url = format!("https://crates.io/crates/{}/{}", lib.name, lib.version);
        assert_eq!(
            self.message,
            Some(format!("Copied link to {} {}", lib.name, lib.version))
        );
        assert!(matches!(self.output.platform_output.commands.as_slice(),
            [OutputCommand::CopyText(link)] if link == &url));
    }
}

#[test]
fn pointer_opens_versioned_links_and_shift_click_copies_them_across_groups() {
    let mut scene = Scene::new();
    let first = &LIBRARIES[0][0];
    scene.text(&format!("{}, {}", first.version, first.license));
    scene.click(first.name);
    scene.assert_opened(first);
    scene.modifiers = Modifiers::SHIFT;
    scene.click(first.name);
    scene.assert_copied(first);
    scene.modifiers = Modifiers::NONE;
    scene.key(Key::End);
    scene.settle();
    let last = LIBRARIES[2].last().unwrap();
    scene.click(last.name);
    scene.assert_opened(last);
    scene.modifiers = Modifiers::SHIFT;
    scene.click(last.name);
    scene.assert_copied(last);
    scene.modifiers = Modifiers::NONE;
    scene.key(Key::Home);
    scene.settle();
    assert_eq!(scene.offset, 0.);
}

#[test]
fn link_uses_shift_at_release_even_when_the_modifier_changes_before_redraw() {
    let mut scene = Scene::new();
    let lib = &LIBRARIES[0][0];
    let pos = scene.text(lib.name).center();
    for (modifiers, after) in [
        (Modifiers::SHIFT, Modifiers::NONE),
        (Modifiers::NONE, Modifiers::SHIFT),
    ] {
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers,
        };
        scene.modifiers = modifiers;
        scene.frame(vec![Event::PointerMoved(pos), button(true)]);
        scene.modifiers = after;
        scene.frame(vec![button(false)]);
        if modifiers.shift {
            scene.assert_copied(lib);
        } else {
            scene.assert_opened(lib);
        }
    }
}

#[test]
fn a_batched_drag_does_not_change_the_modifier_of_the_preceding_click() {
    let mut scene = Scene::new();
    let lib = &LIBRARIES[0][0];
    let point = scene.text(lib.name).center();
    let away = point + vec2(40., 0.);
    let button = |pos, pressed, modifiers| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers,
    };
    for (click, drag) in [
        (Modifiers::SHIFT, Modifiers::NONE),
        (Modifiers::NONE, Modifiers::SHIFT),
    ] {
        scene.modifiers = click;
        scene.frame(vec![Event::PointerMoved(point), button(point, true, click)]);
        scene.modifiers = drag;
        scene.frame(vec![
            button(point, false, click),
            button(point, true, drag),
            Event::PointerMoved(away),
            button(away, false, drag),
        ]);
        if click.shift {
            scene.assert_copied(lib);
        } else {
            scene.assert_opened(lib);
        }
    }
}

#[test]
fn tab_and_enter_follow_the_card_when_scrolled() {
    let mut scene = Scene::new();
    // The scroll container itself may receive focus before the first card.
    let focused = |scene: &Scene| {
        scene
            .ctx
            .memory(|m| m.focused())
            .and_then(|id| scene.ctx.read_response(id))
            .map(|r| r.rect)
    };
    let first = scene.text(LIBRARIES[0][0].name).center();
    let focused_first = |scene: &Scene| {
        focused(scene)
            .is_some_and(|r| r.contains(first) && r.height() < scene.ctx.screen_rect().height())
    };
    for _ in 0..4 {
        scene.key(Key::Tab);
        scene.frame(vec![]);
        if focused_first(&scene) {
            break;
        }
    }
    assert!(focused_first(&scene));
    for _ in 0..8 {
        scene.key(Key::Tab);
        scene.frame(vec![]);
    }
    assert!(scene.offset > 0.);
    scene.key(Key::Enter);
    scene.assert_opened(&LIBRARIES[0][8]);
    scene.modifiers = Modifiers::SHIFT;
    scene.key(Key::Enter);
    scene.assert_copied(&LIBRARIES[0][8]);
    scene.modifiers = Modifiers::NONE;
    scene.frame(
        [true, false]
            .map(|pressed| Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::SHIFT,
            })
            .into(),
    );
    scene.assert_copied(&LIBRARIES[0][8]);
    for key in [Key::Enter, Key::Space] {
        // A stalled frame can batch the initial Shift activation, an
        // unmodified repeat after releasing Shift, and the final key up.
        let event = |pressed, modifiers| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false, // egui infers repeats from the sequence
            modifiers,
        };
        scene.frame(vec![
            event(true, Modifiers::SHIFT),
            event(true, Modifiers::NONE),
            event(false, Modifiers::NONE),
        ]);
        scene.assert_copied(&LIBRARIES[0][8]);
    }
}

#[test]
fn upstream_notice_and_license_scroll_independently_and_dismiss() {
    let mut scene = Scene::new();
    scene.click("Miuix");
    scene.settle();
    scene.text(NOTICE);
    scene.key(Key::End);
    scene.settle();
    scene.text(APACHE);
    assert_eq!(scene.offset, 0.);
    scene.click("Close");
    scene.settle();
    assert!(scene.ctx.memory(|m| m.top_modal_layer().is_none()));
    scene.click("Miuix");
    scene.settle();
    assert!(scene.ctx.memory(|m| m.top_modal_layer().is_some()));
    scene.text(NOTICE);
    scene.key(Key::BrowserBack);
    scene.settle();
    assert!(scene.ctx.memory(|m| m.top_modal_layer().is_none()));
}

#[test]
fn notice_does_not_replay_a_side_button_consumed_by_another_layer() {
    let mut scene = Scene::new();
    scene.click("Miuix");
    scene.settle();
    scene.ctx.on_begin_pass(
        "consume side button",
        std::sync::Arc::new(|ctx| {
            ctx.input_mut(|i| {
                i.events.retain(|e| {
                    !matches!(
                        e,
                        Event::PointerButton {
                            button: PointerButton::Extra1,
                            ..
                        }
                    )
                })
            });
        }),
    );
    for pressed in [true, false] {
        scene.frame(vec![Event::PointerButton {
            pos: Pos2::new(50., 50.),
            button: PointerButton::Extra1,
            pressed,
            modifiers: Modifiers::NONE,
        }]);
    }
    scene.settle();
    scene.text(NOTICE);
    scene.key(Key::BrowserBack);
    scene.settle();
    assert!(scene.ctx.memory(|m| m.top_modal_layer().is_none()));
}

#[test]
fn a_leaving_license_list_cannot_consume_the_new_pages_scroll_keys() {
    let ctx = Context::default();
    let _ = ctx.run(
        RawInput {
            events: vec![Event::Key {
                key: Key::End,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                ui.disable();
                ScrollArea::vertical().show(ui, show);
                assert!(ui.input(|i| i.key_pressed(Key::End)));
            });
        },
    );
}

#[test]
fn a_wrapped_cargo_expression_stays_in_the_scroll_extent_while_clipped() {
    let ctx = Context::default();
    Palette::LIGHT.apply(&ctx);
    let normal = &LIBRARIES[0];
    let index = normal
        .iter()
        .position(|lib| lib.name == "epaint_default_fonts")
        .unwrap();
    let libraries = &normal[index..index + 6];
    let draw = |width, offset| {
        let mut extent = 0.;
        let mut step = 0.;
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 720.))),
            ..Default::default()
        };
        let output = ctx.run(raw, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                ScrollArea::vertical()
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .vertical_scroll_offset(offset)
                    .show(ui, |ui| {
                        step = card(ui, "Miuix", "Apache-2.0").rect.height() + GAP;
                        ui.add_space(GAP);
                        let origin = ui.cursor().top();
                        assert!(rows(ui, libraries, step).is_none());
                        extent = ui.cursor().top() - origin;
                        // Give the first row room to leave even the focus buffer.
                        ui.add_space(720.);
                    });
            });
        });
        let last = libraries.last().unwrap().name;
        let pos = output
            .shapes
            .iter()
            .find_map(|item| match &item.shape {
                Shape::Text(text) if text.galley.text() == last => {
                    Some((text.pos.y + offset).round_ui())
                }
                _ => None,
            })
            .unwrap();
        (step, extent, pos)
    };

    let (step, height, pos) = draw(300., 0.);
    assert!(height > step * libraries.len() as f32);
    assert_eq!(draw(300., 5. * step), (step, height, pos));
    let wide = draw(850., 5. * step);
    assert_eq!(wide.1, wide.0 * libraries.len() as f32);
    assert_eq!(draw(850., 0.), wide);
    assert_eq!(draw(300., 0.), (step, height, pos));
}

#[test]
fn end_tracks_newly_measured_build_licenses_in_a_narrow_viewport() {
    let mut scene = Scene::new();
    scene.width = 300.;
    scene.settle();
    scene.key(Key::End);
    scene.settle();
    assert_eq!(scene.offset, scene.max_offset);
    let last = LIBRARIES[2].last().unwrap();
    scene.modifiers = Modifiers::SHIFT;
    scene.click(last.name);
    scene.assert_copied(last);
    scene.modifiers = Modifiers::NONE;
    scene.key(Key::Home);
    scene.settle();
    assert_eq!(scene.offset, 0.);
}
