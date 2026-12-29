// SPDX-License-Identifier: GPL-3.0-only

use super::{Effects, GLASS, GlassPage, PROGRESSIVE, TITLE};
use egui::{
    CentralPanel, Context, Event, Frame, Id, Key, Modifiers, MouseWheelUnit, Pos2, RawInput, Rect,
    Shape, Vec2, epaint::Primitive, vec2,
};

// The image that ends a transparent foreground capture in gpu::blur.
const FILTERED_BAR: egui::TextureId = egui::TextureId::User(u64::MAX - 6);

#[test]
fn search_skips_the_transparent_page_and_restores_the_scrolled_header_on_exit() {
    check_search_transition(true);
}

#[test]
fn disabling_search_blur_retains_the_material_preview_and_progressive_demo() {
    check_search_transition(false);
}

#[test]
fn search_fades_the_composed_page_without_disabling_its_label_colors() {
    let ctx = Context::default();
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(420., 840.));
    let mut page = GlassPage::default();
    let mut effects = Effects::default();
    let mut draw = |page: &mut GlassPage, time| {
        let input = RawInput {
            screen_rect: Some(screen),
            time: Some(time),
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                page.show(ui, &mut effects);
            });
        });
        let ink = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == "Bluetooth Stack Log" => {
                    Some((t.galley.job.sections[0].format.color, t.opacity_factor))
                }
                _ => None,
            })
            .unwrap();
        let overlays = output.shapes.iter().filter(|s| {
            matches!(&s.shape, Shape::Rect(r) if r.rect == screen && (1..255).contains(&r.fill.a()))
        }).count();
        let header = output.shapes.iter().enumerate().find_map(|(end, item)| {
            let Shape::Mesh(mesh) = &item.shape else {
                return None;
            };
            if mesh.texture_id != FILTERED_BAR || mesh.calc_bounds().width() != screen.width() {
                return None;
            }
            let bounds = mesh.calc_bounds();
            let start = output.shapes[..end]
                .iter()
                .rposition(|s| matches!(&s.shape, Shape::Callback(cb) if cb.rect == bounds))
                .expect("start of the isolated header");
            assert!(
                output.shapes[start..end]
                    .iter()
                    .any(|s| { matches!(&s.shape, Shape::Text(t) if t.galley.text() == TITLE) })
            );
            assert!(
                mesh.vertices
                    .iter()
                    .all(|v| v.color == egui::Color32::WHITE)
            );
            Some(bounds)
        });
        (ink, overlays, header)
    };
    let (ink, _, idle) = draw(&mut page, 0.);
    assert!(idle.is_none());
    page.open_search(&ctx);
    draw(&mut page, 0.1);
    let early = draw(&mut page, 0.13).2.unwrap();
    let (covered, overlays, later) = draw(&mut page, 0.16);
    // The filter halo follows the changing radius while opacity stays one.
    assert!(later.unwrap().height() > early.height());
    assert_eq!(covered, ink);
    // Page fade, search surface and the results background.
    assert!(overlays >= 3);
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
        // The collapsing title and Cancel button can use the same texture.
        // Only the search transition filters the whole progressive header.
        let filtered_header = output.shapes.iter().enumerate().any(|(end, item)| {
            let Shape::Mesh(mesh) = &item.shape else {
                return false;
            };
            if mesh.texture_id != FILTERED_BAR {
                return false;
            }
            let bounds = mesh.calc_bounds();
            let Some(start) = output.shapes[..end]
                .iter()
                .rposition(|s| matches!(&s.shape, Shape::Callback(cb) if cb.rect == bounds))
            else {
                return false;
            };
            output.shapes[start + 1..end].iter().any(|s| {
                matches!(&s.shape, Shape::Callback(cb) if cb.callback
                    .downcast_ref::<crate::effects::Preview>()
                    .is_some_and(|p| p.texture == PROGRESSIVE))
            })
        });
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
        (heading, textures, background, filtered_header)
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
    let (scrolled, textures, _, filtered) = draw(&mut page, 0.5, vec![]);
    assert!(!filtered);
    assert!(scrolled.unwrap() < initial && textures.contains(&PROGRESSIVE));
    page.open_search(&ctx);
    draw(&mut page, 0.6, vec![]);
    let (_, textures, _, filtered) = draw(&mut page, 0.66, vec![]);
    assert!(textures.contains(&PROGRESSIVE));
    assert_eq!(filtered, blur);
    draw(&mut page, 1.1, vec![]);
    let (heading, textures, background, _) = draw(&mut page, 1.2, vec![Event::Text("abc".into())]);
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
    let (heading, textures, _, filtered) = draw(&mut page, 1.36, vec![]);
    assert_eq!(heading, scrolled);
    assert_eq!(filtered, blur);
    assert!(textures.contains(&PROGRESSIVE));
    assert_eq!(ctx.memory(|m| m.top_modal_layer()), Some(modal));
    draw(&mut page, 1.9, vec![]);
    let (restored, textures, _, _) = draw(&mut page, 2., vec![]);
    assert_eq!(restored, scrolled);
    assert!(!textures.contains(&FILTERED_BAR) && textures.contains(&GLASS));
    assert!(ctx.memory(|m| m.top_modal_layer().is_none()));
}
