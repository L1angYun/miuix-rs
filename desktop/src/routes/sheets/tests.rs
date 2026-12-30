// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{
    CentralPanel, Context, Event, FullOutput, Key, MouseWheelUnit, PointerButton, Pos2, RawInput,
    Shape, TouchDeviceId, TouchId, TouchPhase, pos2,
};

#[derive(Default)]
struct Scene {
    ctx: Context,
    demo: SheetDemo,
    background_pager: Option<PagerState>,
    output: FullOutput,
    window: bool,
    time: f64,
}

impl Scene {
    fn new() -> Self {
        let mut scene = Self::default();
        miuix::Palette::LIGHT.apply(&scene.ctx);
        scene.ctx.style_mut(|s| s.animation_time = 0.);
        scene.settle();
        scene
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.time += 1. / 60.;
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 860.))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        self.output = self.ctx.run(raw, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                if let Some(pager) = &mut self.background_pager {
                    pager.update_in(
                        ui,
                        0,
                        2,
                        ui.clip_rect(),
                        Some(PagerGesture::CrossAxis),
                        false,
                    );
                    assert!(!pager.is_dragging());
                    assert_eq!(pager.position(), 0.);
                }
                ui.add_space(60.);
                miuix::VerticalScrollBar::new().show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    self.demo.show(ui);
                });
            });
        });
        self.window = miuix::take_window_popup(&self.ctx);
    }

    fn settle(&mut self) {
        for _ in 0..5 {
            self.frame(vec![]);
        }
    }

    fn label(&self, name: &str) -> Pos2 {
        self.output
            .shapes
            .iter()
            .rev()
            .find_map(|s| {
                if let Shape::Text(t) = &s.shape
                    && t.galley.text() == name
                {
                    let pos = t.visual_bounding_rect().center();
                    return s.clip_rect.contains(pos).then_some(pos);
                }
                None
            })
            .unwrap_or_else(|| panic!("Missing visible {name:?}"))
    }

    fn click_at(&mut self, pos: Pos2) {
        for pressed in [true, false] {
            self.frame(vec![Event::PointerMoved(pos), pointer(pos, pressed)]);
        }
        self.settle();
    }

    fn click(&mut self, label: &str) {
        self.click_at(self.label(label));
    }

    fn key(&mut self, key: Key) {
        self.frame(
            [true, false]
                .into_iter()
                .map(|pressed| Event::Key {
                    key,
                    pressed,
                    repeat: false,
                    modifiers: Default::default(),
                    physical_key: None,
                })
                .collect(),
        );
        self.settle();
    }

    fn scroll(&mut self, distance: f32) {
        self.frame(vec![
            Event::PointerMoved(pos2(240., 480.)),
            Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(0., -distance),
                modifiers: Default::default(),
            },
        ]);
        for _ in 0..40 {
            self.frame(vec![]);
        }
    }

    fn swipe(&mut self, start: f32, end: f32) {
        for (phase, x) in [
            (TouchPhase::Start, start),
            (TouchPhase::Move, (start + end) / 2.),
            (TouchPhase::Move, end),
            (TouchPhase::End, end),
        ] {
            let pos = pos2(x, 490.);
            let mut events = vec![
                Event::Touch {
                    device_id: TouchDeviceId(1),
                    id: TouchId(1),
                    phase,
                    pos,
                    force: None,
                },
                Event::PointerMoved(pos),
            ];
            if phase == TouchPhase::Start {
                events.push(pointer(pos, true));
            } else if phase == TouchPhase::End {
                events.push(pointer(pos, false));
                events.push(Event::PointerGone);
            }
            self.frame(events);
        }
        self.settle();
    }
}

fn pointer(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Default::default(),
    }
}

#[test]
fn separate_window_and_overlay_share_options_but_keep_local_dismiss_settings() {
    // Check the closed preference row itself. The popup also draws both labels.
    let assert_value = |s: &Scene, selected: &str| {
        let title = s.label("DropdownPref");
        let value = s.label(selected);
        assert!(value.x > title.x && (value.y - title.y).abs() < 8.);
    };
    let mut s = Scene::new();
    s.click("Standard sheet in a separate window");
    assert!(s.window && s.demo.window.open);
    assert_value(&s, "Option 1");
    s.click("SwitchPref");
    assert!(!s.demo.settings.checked);
    s.click("DropdownPref");
    s.click("Option 2");
    assert!(s.window && s.demo.window.open);
    assert_eq!(s.demo.settings.choice, 1);
    assert_value(&s, "Option 2");
    s.click("Allow Dismiss");
    s.click("Enable Nested Scroll");
    assert!(!s.demo.window.allow && !s.demo.window.nested);
    s.key(Key::Escape);
    assert!(s.window && s.demo.window.open);
    let header = s.label("BottomSheet");
    s.click_at(pos2(36., header.y));
    assert!(!s.window && !s.demo.window.open);
    s.click("Standard overlay sheet");
    assert!(!s.window && s.demo.overlay.open);
    assert!(s.demo.overlay.allow && s.demo.overlay.nested);
    assert_eq!(s.demo.settings.choice, 1);
    assert_value(&s, "Option 2");
    s.click("SwitchPref");
    assert!(s.demo.settings.checked);
    s.key(Key::BrowserBack);
    assert!(!s.demo.overlay.open);
}

#[test]
fn classic_draft_lives_through_an_interrupted_exit_only() {
    let mut s = Scene::new();
    s.click("Standard overlay sheet");
    s.demo.overlay.text = "Draft".into();
    s.ctx.style_mut(|style| style.animation_time = 0.2);
    s.demo.overlay.open = false;
    s.frame(vec![]);
    s.demo.overlay.open = true;
    s.settle();
    assert_eq!(s.demo.overlay.text, "Draft");
    s.demo.overlay.open = false;
    for _ in 0..80 {
        s.frame(vec![]);
    }
    assert!(s.demo.overlay.text.is_empty());
}

#[test]
fn half_sheet_is_content_sized_and_more_settings_closes_it() {
    let mut s = Scene::new();
    s.click("Half GlassBottomSheet");
    assert!(s.demo.half && !s.demo.full && !s.window);
    let header = s.label("Half BottomSheet");
    assert!(header.y > 180.);
    assert!(s.label("Setting 5").y > s.label("Setting 1").y);
    s.click("Setting 1");
    assert!(s.demo.half);
    s.click("Text field");
    s.frame(vec![Event::Text("Saved draft".into())]);
    assert_eq!(s.demo.glass.text, "Saved draft");
    s.click("More settings");
    assert!(!s.demo.half);
    s.click("Half GlassBottomSheet");
    s.label("Saved draft");
    let header = s.label("Half BottomSheet");
    s.click_at(pos2(386., header.y));
    assert!(!s.demo.half);
}

#[test]
fn glass_sheet_actions_keep_the_same_icon_and_hit_bounds_at_rest() {
    let mut s = Scene::new();
    for (entry, title) in [
        ("GlassBottomSheet", "Glass BottomSheet"),
        ("Half GlassBottomSheet", "Half BottomSheet"),
    ] {
        for right in [false, true] {
            s.click(entry);
            assert_eq!(header_button_surfaces(&s), 0);
            let y = s.label(title).y;
            let screen = s.ctx.screen_rect();
            let side = GlassBottomSheetDefaults::BUTTON_SIZE;
            let inset = GlassBottomSheetDefaults::INSIDE_MARGIN.x;
            let left = if right {
                screen.right() - inset - side
            } else {
                screen.left() + inset
            };
            let (button, icon) = s
                .output
                .shapes
                .iter()
                .find_map(|item| {
                    let Shape::Mesh(mesh) = &item.shape else {
                        return None;
                    };
                    let clip = item.clip_rect;
                    (matches!(mesh.texture_id, TextureId::Managed(_))
                        && clip.left() == left
                        && clip.size() == Vec2::splat(side)
                        && clip.y_range().contains(y))
                    .then(|| (clip, mesh.calc_bounds()))
                })
                .expect("missing glass action beside the sheet title");
            assert_eq!(icon.size(), Vec2::splat(28.));
            // Symbol painting snaps the centered bitmap to physical pixels.
            assert!(icon.center().distance(button.center()) <= 0.5 / s.ctx.pixels_per_point());
            // Exercise the tappable margin outside the icon.
            s.click_at(button.left_center() + vec2(1., 0.));
            assert!(!s.demo.half && !s.demo.full);
        }
    }
}

#[test]
fn full_sheet_pins_tabs_and_restores_each_pages_scroll_before_done() {
    let mut s = Scene::new();
    s.click("GlassBottomSheet");
    assert!(s.demo.full && !s.demo.half && !s.window);
    // This sheet fills the viewport. A tap on the selected tab belongs to
    // the header, even near the top of the screen where a short sheet has a scrim.
    s.click("Featured");
    assert!(s.demo.full);
    assert_eq!(s.demo.glass.tab, 0);
    let header = s.label("Shortcuts");
    let item = s.label("Sheet item 2");
    assert!(sheet_blur(&s).is_none());
    assert_eq!(header_button_surfaces(&s), 0);
    s.scroll(180.);
    let blur = sheet_blur(&s).expect("a scrolled glass header needs a scoped blur");
    assert_eq!((blur.radius, blur.direction, blur.curve), (20., 0, 1.));
    assert_eq!(header_button_surfaces(&s), 2);
    assert!(s.demo.glass.offsets[0] > 100.);
    let offset = s.demo.glass.offsets[0];
    assert!(s.label("Sheet item 2").y < item.y - 100.);
    assert!(s.label("Shortcuts").distance(header) < 1.);
    s.click("Shortcuts");
    assert_eq!(s.demo.glass.tab, 1);
    assert_eq!(s.demo.glass.offsets[1], 0.);
    assert!(sheet_blur(&s).is_none());
    assert_eq!(header_button_surfaces(&s), 0);
    assert!(s.label("Shortcut 1").y > header.y);
    s.scroll(80.);
    assert!(s.demo.glass.offsets[1] > 40.);
    s.click("Featured");
    assert_eq!(s.demo.glass.tab, 0);
    assert!((s.demo.glass.offsets[0] - offset).abs() < 1.);
    s.scroll(3000.);
    s.click("Done");
    assert!(!s.demo.full);
}

fn header_button_surfaces(scene: &Scene) -> usize {
    fn count(shape: &Shape) -> usize {
        match shape {
            Shape::Vec(children) => children.iter().map(count).sum(),
            Shape::Mesh(mesh) if mesh.texture_id == OVERLAY_GLASS => {
                let size = mesh.calc_bounds().size();
                let side = GlassBottomSheetDefaults::BUTTON_SIZE;
                usize::from((size.x - side).abs() < 2. && (size.y - side).abs() < 2.)
            }
            _ => 0,
        }
    }
    scene.output.shapes.iter().map(|s| count(&s.shape)).sum()
}

fn sheet_blur(scene: &Scene) -> Option<crate::effects::Config> {
    use egui::epaint::Primitive;
    let jobs = scene
        .ctx
        .tessellate(scene.output.shapes.clone(), scene.output.pixels_per_point);
    jobs.windows(2).find_map(|pair| {
        let [Primitive::Callback(marker), Primitive::Mesh(mesh)] =
            [&pair[0].primitive, &pair[1].primitive]
        else {
            return None;
        };
        let preview = marker.callback.downcast_ref::<crate::effects::Preview>()?;
        (preview.texture == TextureId::User(u64::MAX - 3) && mesh.texture_id == preview.texture)
            .then_some(preview.config)
    })
}

#[test]
fn swipes_inside_modal_sheet_move_between_featured_and_shortcuts() {
    let mut s = Scene::new();
    s.click("GlassBottomSheet");
    s.background_pager = Some(PagerState::new(0));
    s.swipe(380., 48.);
    assert_eq!(s.demo.glass.tab, 1);
    assert!(s.demo.full);
    s.label("Shortcut 1");
    s.swipe(48., 380.);
    assert_eq!(s.demo.glass.tab, 0);
    s.label("Drag or scroll");
    s.key(Key::Escape);
    assert!(!s.demo.full);
}

#[test]
fn animated_pager_keeps_shortcuts_and_its_offset_on_reopening() {
    let mut s = Scene::new();
    s.ctx.style_mut(|style| style.animation_time = 0.2);
    s.click("GlassBottomSheet");
    for _ in 0..50 {
        s.frame(vec![]);
    }
    s.click("Shortcuts");
    assert_eq!(s.demo.glass.tab, 1);
    assert!((0.0..1.0).contains(&s.demo.glass.pager.position()));
    for _ in 0..60 {
        s.frame(vec![]);
    }
    assert_eq!(s.demo.glass.pager.position(), 1.);
    s.scroll(160.);
    let offset = s.demo.glass.offsets[1];
    assert!(offset > 90.);
    s.key(Key::Escape);
    for _ in 0..60 {
        s.frame(vec![]);
    }
    assert!(!s.demo.full);
    s.click("GlassBottomSheet");
    for _ in 0..50 {
        s.frame(vec![]);
    }
    assert!(s.demo.full);
    assert_eq!(s.demo.glass.tab, 1);
    assert!((s.demo.glass.offsets[1] - offset).abs() < 1.);
}

#[test]
fn classic_sheet_scrims_stop_at_the_live_desktop_caption() {
    for window in [false, true] {
        let ctx = Context::default();
        let colors = Colors::fixed(false);
        colors.apply(&ctx);
        ctx.style_mut(|style| style.animation_time = 0.);
        let mut sheet = Classic {
            open: true,
            ..Classic::default()
        };
        let mut settings = SharedSettings::default();
        let dim = if window {
            colors.window_dimming
        } else {
            colors.window_dimming.to_opaque().gamma_multiply(0.2)
        };
        for (step, caption) in [0., miuix::MIUIX_CAPTION_BAR_HEIGHT, 0.]
            .into_iter()
            .enumerate()
        {
            let screen = Rect::from_min_size(Pos2::ZERO, vec2(420., 720.));
            let raw = RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let out = ctx.run(raw, |ctx| {
                if caption > 0. {
                    egui::TopBottomPanel::top("title-space")
                        .frame(Frame::NONE)
                        .exact_height(caption)
                        .show(ctx, |_| {});
                }
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    sheet.show(ui, window, &mut settings);
                });
            });
            if step == 0 {
                continue; // Initial modal measurement can be invisible.
            }
            let mut client = screen;
            client.min.y += caption;
            assert!(out.shapes.iter().any(|s| matches!(&s.shape,
                Shape::Rect(r) if r.fill == dim && r.rect.intersect(s.clip_rect) == client
            )));
        }
    }
}
