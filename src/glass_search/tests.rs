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
}

impl Scene {
    fn new() -> Self {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut scene = Self {
            ctx,
            open: true,
            query: "stale".into(),
        };
        scene.frame(vec![]);
        scene.frame(vec![]);
        scene
    }

    fn frame(&mut self, events: Vec<Event>) -> Option<GlassSearchResponse<String>> {
        let mut result = None;
        let _ = self.ctx.run(raw(events), |ctx| {
            result = GlassSearchOverlay::new("test").show(
                ctx,
                &mut self.open,
                &mut self.query,
                |_, query| query.to_owned(),
            );
        });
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
    assert!(done.submitted && !done.field.has_focus());
    assert_eq!(done.inner, "米");
    assert!(scene.open);
    scene.frame(vec![key(Key::Escape)]);
    assert!(!scene.open && scene.query.is_empty());
    assert!(scene.frame(vec![]).is_none());
}

#[test]
fn background_hides_keyboard_clear_refocuses_and_cancel_resets() {
    let mut scene = Scene::new();
    scene.frame(vec![Event::Text("Glass".into())]);
    scene.click(pos2(130., 310.));
    let result = scene.frame(vec![]).unwrap();
    assert!(scene.open && !result.field.has_focus());
    assert_eq!(result.inner, "Glass");
    scene.click(result.clear.unwrap().rect.center());
    assert!(scene.query.is_empty());
    let result = scene.frame(vec![]).unwrap();
    assert!(result.field.has_focus() && result.clear.is_none());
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
    let (full, hidden) = overlay.rectangles(screen, 0.);
    assert_eq!(full.size(), vec2(396., 44.));
    assert_eq!(full.min, pos2(17., 23.));
    assert!(!hidden.is_positive());
    let (field, cancel) = overlay.rectangles(screen, 1.);
    assert_eq!(field.size(), vec2(342., 44.));
    assert_eq!(field.min, pos2(17., 47.));
    assert_eq!(cancel.left() - field.right(), 10.);
    assert_eq!(overlay.content_top(), 84.);
    let (rtl, action) = overlay.right_to_left(true).rectangles(screen, 1.);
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
