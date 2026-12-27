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
    message: Option<String>,
}

impl Scene {
    fn new() -> Self {
        let mut scene = Self::default();
        Palette::LIGHT.apply(&scene.ctx);
        scene.ctx.style_mut(|s| s.animation_time = 0.);
        scene.settle();
        scene
    }

    fn frame(&mut self, events: Vec<Event>) {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(410., 620.))),
            time: Some(self.ctx.cumulative_frame_nr() as f64 * 0.1),
            events,
            ..Default::default()
        };
        self.output = self.ctx.run(raw, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                let result = ScrollArea::vertical().animated(false).show(ui, show);
                self.message = result.inner;
                self.offset = result.state.offset.y;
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
                modifiers: Modifiers::NONE,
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
                    modifiers: Modifiers::NONE,
                })
                .to_vec(),
        );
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
fn pointer_copies_versioned_link_and_end_reaches_last_build_dependency() {
    let mut scene = Scene::new();
    let first = &LIBRARIES[0][0];
    scene.text(&format!("{}, {}", first.version, first.license));
    scene.click(first.name);
    scene.assert_copied(first);
    scene.key(Key::End);
    scene.settle();
    let last = LIBRARIES[2].last().unwrap();
    scene.click(last.name);
    scene.assert_copied(last);
    scene.key(Key::Home);
    scene.settle();
    assert_eq!(scene.offset, 0.);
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
    scene.assert_copied(&LIBRARIES[0][8]);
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
