// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{Pos2, RawInput, epaint::Primitive};

fn raw(events: Vec<Event>) -> RawInput {
    RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 840.))),
        events,
        ..Default::default()
    }
}

fn key(key: Key) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

struct Scene {
    ctx: Context,
    open: bool,
    query: String,
    ime: bool,
}

impl Scene {
    fn new() -> Self {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut scene = Self {
            ctx,
            open: true,
            query: "stale".into(),
            ime: false,
        };
        scene.frame(vec![]);
        scene.frame(vec![]);
        scene
    }

    fn frame(&mut self, events: Vec<Event>) -> Option<GlassSearchResponse<String>> {
        let mut result = None;
        let out = self.ctx.run(raw(events), |ctx| {
            result = GlassSearchOverlay::new("test").show(
                ctx,
                &mut self.open,
                &mut self.query,
                |_, query| query.to_owned(),
            );
        });
        self.ime = out.platform_output.ime.is_some();
        result
    }

    fn click(&mut self, pos: Pos2) {
        for pressed in [true, false] {
            self.frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
    }
}

#[test]
fn keyboard_and_ime_commit_do_not_accidentally_close_search() {
    let mut scene = Scene::new();
    assert!(scene.query.is_empty());
    assert!(scene.frame(vec![]).unwrap().field.has_focus());
    scene.frame(vec![
        Event::Ime(ImeEvent::Enabled),
        Event::Ime(ImeEvent::Preedit("mi".into())),
    ]);
    let commit = scene
        .frame(vec![
            Event::Ime(ImeEvent::Commit("米".into())),
            key(Key::Enter),
        ])
        .unwrap();
    assert!(!commit.submitted);
    assert!(commit.field.has_focus());
    assert_eq!(scene.query, "米");
    let done = scene.frame(vec![key(Key::Enter)]).unwrap();
    assert!(done.submitted && done.field.has_focus());
    assert!(!scene.ime);
    scene.frame(vec![]);
    assert!(!scene.ime);
    scene.click(done.field.rect.center());
    assert!(scene.ime);
    assert_eq!(done.inner, "米");
    assert!(scene.open);
    scene.frame(vec![key(Key::Escape)]);
    assert!(scene.open);
    let mut release = key(Key::Escape);
    if let Event::Key { pressed, .. } = &mut release {
        *pressed = false;
    }
    scene.frame(vec![release]);
    assert!(!scene.open && scene.query.is_empty());
    assert!(scene.frame(vec![]).is_none());
}

#[test]
fn background_hides_keyboard_clear_refocuses_and_cancel_resets() {
    let mut scene = Scene::new();
    assert_eq!(
        scene
            .frame(vec![Event::Text("Glass".into())])
            .unwrap()
            .inner,
        "Glass"
    );
    scene.click(pos2(130., 310.));
    let result = scene.frame(vec![]).unwrap();
    assert!(scene.open && result.field.has_focus());
    assert!(!scene.ime);
    assert_eq!(result.inner, "Glass");
    scene.click(result.clear.unwrap().rect.center());
    assert!(scene.query.is_empty());
    let result = scene.frame(vec![]).unwrap();
    assert!(result.field.has_focus() && result.clear.is_none());
    assert!(scene.ime);
    scene.frame(vec![Event::Text("again".into())]);
    scene.click(result.cancel.rect.center());
    assert!(!scene.open && scene.query.is_empty());
    scene.open = true;
    scene.query = "old".into();
    scene.frame(vec![]);
    assert!(scene.query.is_empty());
    assert!(scene.frame(vec![]).unwrap().field.has_focus());
}

#[test]
fn geometry_is_reversible_and_respects_safe_insets_and_direction() {
    let screen = Rect::from_min_size(pos2(5., 11.), vec2(420., 840.));
    let overlay = GlassSearchOverlay::new("test")
        .top_inset(24.)
        .search_top_padding(8.);
    let (full, hidden) = overlay.rectangles(screen, 0., 1.);
    assert_eq!(full.size(), vec2(396., 44.));
    assert_eq!(full.min, pos2(17., 23.));
    assert!(!hidden.is_positive());
    let (field, cancel) = overlay.rectangles(screen, 1., 1.);
    assert_eq!(field.size(), vec2(342., 44.));
    assert_eq!(field.min, pos2(17., 47.));
    assert_eq!(cancel.left() - field.right(), 10.);
    assert_eq!(overlay.content_top(), 84.);
    let (rtl, action) = overlay.right_to_left(true).rectangles(screen, 1., 1.);
    assert_eq!(rtl.left() - action.right(), 10.);
    assert_eq!(action.left(), field.left());
    let mut transition = Transition::default();
    transition.switch(true, 0., true);
    let sample = transition.sample(0.08, true);
    assert!(sample.progress > 0. && sample.progress < 1.);
    assert_eq!(sample.cancel, 0.);
    assert_eq!(transition.sample(0.4, true).progress, 1.);
    transition.switch(false, 0.08, true);
    assert_eq!(transition.sample(0.08, true).progress, sample.progress);
    assert_eq!(transition.sample(0.5, true).progress, 0.);
}

#[test]
fn short_scroll_reveals_the_header_and_material_only_after_overlap() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let (glass, band) = (TextureId::User(700), TextureId::User(701));
    let mut open = true;
    let mut query = String::new();
    let mut draw = |offset, enabled| {
        let output = ctx.run(raw(vec![]), |ctx| {
            GlassSearchOverlay::new("results")
                .backdrop_texture(glass)
                .progressive_texture(band)
                .scroll_offset(offset)
                .scroll_material_threshold(12.)
                .ime_inset(176.)
                .blur_enabled(enabled)
                .show(ctx, &mut open, &mut query, |ui, _| {
                    assert_eq!(ui.max_rect().height(), 664.);
                    ui.painter().rect_filled(ui.max_rect(), 0., Color32::BLACK);
                });
        });
        let meshes = ctx.tessellate(output.shapes, output.pixels_per_point);
        let has = |id| {
            meshes
                .iter()
                .any(|m| matches!(&m.primitive, Primitive::Mesh(mesh) if mesh.texture_id == id))
        };
        (has(glass), has(band))
    };
    draw(0., true);
    assert_eq!(draw(0., true), (false, false));
    assert_eq!(draw(1., true), (false, true));
    assert_eq!(draw(14., true), (true, true));
    assert_eq!(draw(14., false), (false, false));
    assert_eq!(draw(0., true), (false, false));
}

#[test]
fn closing_keeps_the_modal_shield_until_the_fade_finishes() {
    let ctx = Context::default();
    let mut query = String::new();
    let mut frame = |time, showing| {
        let mut open = showing;
        let mut active = false;
        let _ = ctx.run(
            RawInput {
                time: Some(time),
                ..raw(vec![])
            },
            |ctx| {
                active = GlassSearchOverlay::new("fade")
                    .show(ctx, &mut open, &mut query, |_, _| {})
                    .is_some();
            },
        );
        active
    };
    assert!(frame(0., true));
    assert!(frame(0.5, true));
    assert!(frame(0.55, false));
    assert!(frame(0.63, false));
    assert!(ctx.memory(|m| m.top_modal_layer().is_some()));
    assert!(!frame(1., false));
}

#[test]
fn a_closed_mount_clears_once_and_disposes_after_a_gap() {
    let mut scene = Scene {
        ctx: Context::default(),
        open: false,
        query: "stale".into(),
        ime: false,
    };
    assert!(scene.frame(vec![]).is_none());
    assert!(scene.query.is_empty());
    scene.query = "hoisted".into();
    assert!(scene.frame(vec![]).is_none());
    assert_eq!(scene.query, "hoisted");
    let _ = scene.ctx.run(raw(vec![]), |_| {});
    assert!(scene.frame(vec![]).is_none());
    assert!(scene.query.is_empty());
}

#[test]
fn first_character_and_clear_have_no_frame_of_stale_results() {
    let mut scene = Scene::new();
    let first = scene.frame(vec![Event::Text("x".into())]).unwrap();
    assert_eq!(first.inner, "x");
    let pos = first.clear.unwrap().rect.center();
    for pressed in [true, false] {
        let result = scene
            .frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ])
            .unwrap();
        assert_eq!(result.inner, if pressed { "x" } else { "" });
        assert_eq!(result.field.changed(), !pressed);
    }
}

#[test]
fn physical_end_spacing_truncates_after_scaling() {
    let overlay = GlassSearchOverlay::new("rounding");
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(720., 1563.) / 1.75);
    for (progress, expected) in [(0., 678.), (0.5, 631.), (1., 584.)] {
        let (bar, _) = overlay.rectangles(screen, progress, 1.75);
        assert!((bar.width() * 1.75 - expected).abs() < 0.001);
    }
}

#[test]
fn threshold_material_keeps_its_base_fill_under_the_glass() {
    let ctx = Context::default();
    let mut fill = Color32::TRANSPARENT;
    let output = ctx.run(raw(vec![]), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            fill = Colors::of(ui).surface_container_high;
            GlassSearchOverlay::new("base")
                .scroll_material_threshold(12.)
                .backdrop_texture(TextureId::User(101))
                .pill(
                    ui,
                    Rect::from_min_size(pos2(20., 20.), vec2(200., 44.)),
                    1.,
                    fill,
                );
        });
    });
    assert!(
        output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Path(p) if p.fill == fill))
    );
    assert!(ctx.tessellate(output.shapes, output.pixels_per_point).iter()
        .any(|j| matches!(&j.primitive, Primitive::Mesh(m) if m.texture_id == TextureId::User(101))));
}

#[test]
fn cancel_accepts_input_during_delay_and_blurs_the_whole_layer_in_pixels() {
    let ctx = Context::default();
    let mut query = String::new();
    let mut open = true;
    let mut frame = |time| {
        let mut enabled = false;
        let _ = ctx.run(
            RawInput {
                time: Some(time),
                ..raw(vec![])
            },
            |ctx| {
                let out = GlassSearchOverlay::new("filter")
                    .foreground_filter(|painter, slot, _, alpha, radius| {
                        assert!(painter.ctx().graphics_mut(|g| {
                            g.entry(painter.layer_id()).next_idx().0 > slot.0 + 1
                        }));
                        painter
                            .ctx()
                            .data_mut(|d| d.insert_temp(Id::new("sample"), (alpha, radius)));
                    })
                    .show(ctx, &mut open, &mut query, |_, _| {})
                    .unwrap();
                enabled = out.cancel.enabled() && out.cancel.rect.intersects(ctx.screen_rect());
            },
        );
        enabled
    };
    frame(0.);
    assert!(frame(0.09));
    assert!(
        ctx.data(|d| d.get_temp::<(f32, f32)>(Id::new("sample")))
            .is_none()
    );
    assert!(frame(0.115));
    let (alpha, radius) = ctx
        .data(|d| d.get_temp::<(f32, f32)>(Id::new("sample")))
        .unwrap();
    assert!((alpha - 0.1).abs() < 0.001);
    assert!((radius - 45.).abs() < 0.001);
}
