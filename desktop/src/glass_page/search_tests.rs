// SPDX-License-Identifier: GPL-3.0-only

use super::{Effects, FOREGROUND, GLASS, GlassPage, PROGRESSIVE};
use egui::{
    CentralPanel, Context, Event, Frame, Id, Key, Modifiers, MouseWheelUnit, Pos2, RawInput, Rect,
    Shape, Vec2, epaint::Primitive, vec2,
};

#[test]
fn search_skips_the_transparent_page_and_restores_the_scrolled_header_on_exit() {
    check_search_transition(true);
}

#[test]
fn disabling_search_blur_retains_the_material_preview_and_progressive_demo() {
    check_search_transition(false);
}

fn check_search_transition(blur: bool) {
    let ctx = Context::default();
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(420., 840.));
    let mut effects = Effects::default();
    let mut page = GlassPage {
        material: 3,
        blur,
        ..Default::default()
    };
    let mut draw = |page: &mut GlassPage, time, events| {
        let input = RawInput {
            screen_rect: Some(screen),
            time: Some(time),
            events,
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                assert!(!page.show(ui, &mut effects));
            });
        });
        // The renderer consumes the preview once per frame, including when
        // only the search layer is mounted.
        let preview = ctx.data_mut(|d| d.remove_temp::<usize>(Id::new("glass-material")));
        assert_eq!(preview, Some(page.material));
        let heading = output.shapes.iter().find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == "TabRow" => Some(t.pos.y),
            _ => None,
        });
        let background = output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, Shape::Rect(r) if r.rect == screen && r.fill.a() == 255));
        let jobs = ctx.tessellate(output.shapes, output.pixels_per_point);
        let mut textures = Vec::new();
        for job in jobs {
            match job.primitive {
                Primitive::Mesh(m) => textures.push(m.texture_id),
                Primitive::Callback(cb) if cb.callback.is::<crate::effects::Preview>() => {
                    assert!(heading.is_some(), "hidden page requested a blur capture");
                }
                _ => {}
            }
        }
        (heading, textures, background)
    };

    let initial = draw(&mut page, 0., vec![]).0.unwrap();
    // Move past the large title so the list itself has scrolled. A small
    // partial collapse now settles independently while search is opening.
    let mut events = vec![Event::PointerMoved(screen.center())];
    events.extend(std::iter::repeat_n(
        Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0., -6.),
            modifiers: Modifiers::NONE,
        },
        12,
    ));
    draw(&mut page, 0.1, events);
    let (scrolled, textures, _) = draw(&mut page, 0.5, vec![]);
    assert!(scrolled.unwrap() < initial && textures.contains(&PROGRESSIVE));
    page.open_search(&ctx);
    draw(&mut page, 0.6, vec![]);
    assert_eq!(draw(&mut page, 0.66, vec![]).1.contains(&FOREGROUND), blur);
    draw(&mut page, 1.1, vec![]);
    let (heading, textures, background) = draw(&mut page, 1.2, vec![Event::Text("abc".into())]);
    assert_eq!(page.query, "abc");
    assert!(background && heading.is_none());
    assert!(!textures.contains(&GLASS) && !textures.contains(&PROGRESSIVE));
    assert!(!textures.contains(&crate::gpu::SEARCH_GLASS));
    let modal = ctx.memory(|m| m.top_modal_layer()).unwrap();
    let back = Event::Key {
        key: Key::BrowserBack,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    draw(&mut page, 1.3, vec![back]);
    assert!(!page.search && page.query.is_empty());
    let (heading, textures, _) = draw(&mut page, 1.36, vec![]);
    assert_eq!(heading, scrolled);
    assert_eq!(textures.contains(&FOREGROUND), blur);
    assert!(textures.contains(&PROGRESSIVE));
    assert_eq!(ctx.memory(|m| m.top_modal_layer()), Some(modal));
    draw(&mut page, 1.9, vec![]);
    let (restored, textures, _) = draw(&mut page, 2., vec![]);
    assert_eq!(restored, scrolled);
    assert!(!textures.contains(&FOREGROUND) && textures.contains(&GLASS));
    assert!(ctx.memory(|m| m.top_modal_layer().is_none()));
}
