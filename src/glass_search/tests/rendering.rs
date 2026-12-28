// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::theme::Palette;

#[test]
fn the_empty_hint_disappears_on_the_first_mark_without_hiding_the_caret() {
    for palette in [Palette::LIGHT, Palette::DARK] {
        let ctx = Context::default();
        palette.apply(&ctx);
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut query = String::new();
        let mut open = true;
        let mut show = |events| {
            ctx.run(raw(events), |ctx| {
                GlassSearchOverlay::new("hint").label("Find").show(
                    ctx,
                    &mut open,
                    &mut query,
                    |_, _| {},
                );
            })
        };
        let labels = |out: &egui::FullOutput| {
            out.shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.job.text == "Find" => {
                        Some(t.galley.job.sections[0].format.color)
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        show(vec![]);
        let empty = show(vec![]);
        assert!(empty.platform_output.ime.is_some());
        assert_eq!(labels(&empty), [palette.on_surface_container_high]);
        let mark = show(vec![Event::Ime(ImeEvent::Preedit("ni".into()))]);
        assert!(mark.platform_output.ime.is_some() && labels(&mark).is_empty());
        let cancel = show(vec![Event::Ime(ImeEvent::Disabled)]);
        assert_eq!(labels(&cancel), [palette.on_surface_container_high]);
        let typed = show(vec![Event::Text("x".into())]);
        assert!(labels(&typed).is_empty());
        assert!(typed.platform_output.events.iter().any(|event| {
            let info = event.widget_info();
            info.hint_text.as_deref() == Some("Find")
                && info.current_text_value.as_deref() == Some("x")
        }));
        assert_eq!(
            labels(&show(vec![key(Key::Backspace)])),
            [palette.on_surface_container_high]
        );
    }
}

#[test]
fn scrolling_reuses_only_visible_steady_header_geometry_and_recaptures_pixels() {
    let ctx = Context::default();
    let id = TextureId::User(905);
    let render = |alpha: f32, top: f32| {
        let out = ctx.run(raw(vec![]), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let overlay = GlassSearchOverlay::new("header")
                    .progressive_texture(id)
                    .top_inset(top)
                    .progressive_capture(|ui, id| egui::PaintCallback {
                        rect: ui.max_rect(),
                        callback: Arc::new(id),
                    });
                overlay.header(ui, ui.max_rect(), alpha, Color32::WHITE);
            });
        });
        let mut callbacks = 0;
        let mut image = None;
        for entry in out.shapes {
            match entry.shape {
                egui::Shape::Callback(_) => callbacks += 1,
                egui::Shape::Mesh(m) if m.texture_id == id => image = Some(m),
                _ => {}
            }
        }
        assert_eq!(callbacks, usize::from(alpha > 0.));
        image
    };
    let first = render(1., 0.).unwrap();
    assert!(Arc::ptr_eq(&first, &render(1., 0.).unwrap()));
    let resized = render(1., 8.).unwrap();
    assert!(!Arc::ptr_eq(&first, &resized));
    assert!(!Arc::ptr_eq(&resized, &render(0.5, 8.).unwrap()));
    let stable = render(1., 8.).unwrap();
    assert!(render(0., 8.).is_none());
    assert!(!Arc::ptr_eq(&stable, &render(1., 8.).unwrap()));
}
