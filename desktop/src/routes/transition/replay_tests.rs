// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{
    Color32, ColorImage, FullOutput, Pos2, RawInput, Rect, Shape, TextureId, TextureOptions,
};
use std::sync::Arc;

fn screen() -> Rect {
    Rect::from_min_size(Pos2::ZERO, vec2(360., 480.))
}

fn frame(ctx: &Context, mut content: impl FnMut(&mut Ui)) -> FullOutput {
    ctx.run(
        RawInput {
            screen_rect: Some(screen()),
            ..Default::default()
        },
        |ctx| {
            let mut host = Ui::new(
                ctx.clone(),
                Id::new("host"),
                UiBuilder::new().max_rect(screen()),
            );
            content(&mut host);
        },
    )
}

fn upper(removing: bool) -> NavLayer<'static, ()> {
    NavLayer {
        key: &(),
        id: Id::new("detail"),
        index: 1,
        translation: 0.,
        translation_y: 0.,
        opacity: 1.,
        scrim: 0.,
        interactive: !removing,
        resumed: !removing,
        removing,
    }
}

fn activity(driver: &NavDriver, now: f64) -> Transition<'_> {
    Transition {
        screen: screen(),
        palette: Palette::LIGHT,
        upper_id: Some(upper(false).id),
        expansion: None,
        cross: Some(driver.cross_activity_sample(screen().size(), 1., now)),
        driver,
        dim: true,
        corner_clip: true,
        squircle: true,
    }
}

#[test]
fn classic_and_predictive_close_stop_drawing_the_departed_page_but_keep_the_scrim() {
    for predictive in [false, true] {
        let ctx = Context::default();
        let mut driver = NavDriver::new(1);
        driver.set_cross_activity(true);
        if predictive {
            assert!(driver.begin_back(0.));
            driver.predict_back(0.3);
            driver.release_back(0., true, 0.);
        } else {
            driver.animate_to(0, 0.);
        }
        let mut draws = 0;
        for (now, visible) in [(0.06, true), (0.2, false)] {
            driver.advance(now);
            assert!(driver.depth() > 0.);
            let out = frame(&ctx, |ui| {
                activity(&driver, now).show(
                    ui,
                    &mut NavLifecycle::default(),
                    upper(true),
                    |_, _| {
                        draws += 1;
                    },
                );
            });
            assert_eq!(draws, 1);
            let masked = out
                .shapes
                .iter()
                .any(|s| matches!(s.shape, Shape::Callback(_)));
            assert_eq!(masked, visible);
            let scrim = out.shapes.iter().any(|s| {
                matches!(&s.shape, Shape::Rect(r) if r.rect == screen() && r.fill.a() > 0 && r.fill.a() < 255)
            });
            assert_eq!(scrim, predictive);
        }
    }
}

#[test]
fn opening_delay_keeps_input_and_an_unmoved_page_shares_the_cached_mesh() {
    let ctx = Context::default();
    let mut driver = NavDriver::new(0);
    driver.set_cross_activity(true);
    driver.animate_to(1, 0.);
    let Shape::Mesh(cached) = Shape::image(
        TextureId::default(),
        screen(),
        Rect::from_min_max(Pos2::ZERO, egui::pos2(1., 1.)),
        Color32::WHITE,
    ) else {
        unreachable!()
    };
    for (now, visible) in [(0.025, false), (0.5, true)] {
        driver.advance(now);
        let mut interactive = false;
        let out = frame(&ctx, |ui| {
            activity(&driver, now).show(
                ui,
                &mut NavLifecycle::default(),
                upper(false),
                |page, _| {
                    interactive = page.is_enabled();
                    page.painter().add(Shape::Mesh(cached.clone()));
                },
            );
        });
        assert!(interactive);
        let mesh = out.shapes.iter().find_map(|s| match &s.shape {
            Shape::Mesh(mesh) => Some(mesh),
            _ => None,
        });
        assert_eq!(mesh.is_some(), visible);
        if let Some(mesh) = mesh {
            assert!(Arc::ptr_eq(mesh, &cached));
        }
    }
}

// Mirror a text atlas page swap without depending on a particular font or
// GPU. The source recording becomes the only owner when this helper returns.
fn record_page(ui: &mut Ui, color: Color32) -> (TextureId, NavTransitionSource) {
    let page = ui.ctx().load_texture(
        "glyph page",
        ColorImage::filled([2; 2], color),
        TextureOptions::LINEAR,
    );
    let rect = screen().shrink(32.);
    let (_, source) = NavTransitionSource::capture(
        ui,
        NavSourceShape::Corners([16.; 4]),
        Color32::WHITE,
        |ui| {
            ui.painter().image(
                page.id(),
                rect,
                Rect::from_min_max(Pos2::ZERO, egui::pos2(1., 1.)),
                Color32::WHITE,
            );
            ui.interact(rect, Id::new("trigger"), Sense::click())
        },
    );
    (page.id(), source)
}

#[test]
fn a_live_page_replaces_the_frozen_recording_for_one_pass_then_releases_its_texture() {
    let ctx = Context::default();
    let mut pressed = None;
    frame(&ctx, |ui| pressed = Some(record_page(ui, Color32::RED)));
    let (old_id, original) = pressed.unwrap();
    for _ in 0..3 {
        assert!(!frame(&ctx, |_| {}).textures_delta.free.contains(&old_id));
    }
    let mut driver = NavDriver::new(1);
    assert!(driver.begin_back(0.));
    driver.predict_back(0.9);
    let mut lifecycle = NavLifecycle::default();
    let transition = Transition {
        expansion: Some(&original),
        cross: None,
        ..activity(&driver, 0.)
    };
    for live in [true, false] {
        let mut expected = old_id;
        let out = frame(&ctx, |ui| {
            original.request_live(&ctx);
            if live {
                expected = record_page(ui, Color32::BLUE).0;
                assert_ne!(expected, old_id);
            }
            transition.show(ui, &mut lifecycle, upper(false), |_, _| {});
        });
        let drawn: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Mesh(m) => Some(m.texture_id),
                _ => None,
            })
            .collect();
        assert_eq!(drawn, [expected]);
        assert!(!out.textures_delta.free.contains(&old_id));
        if live {
            assert!(out.textures_delta.set.iter().any(|(id, _)| *id == expected));
            // The desktop renderer applies frees only after submitting draws.
            assert!(out.textures_delta.free.contains(&expected));
        }
    }
    drop(original);
    assert!(frame(&ctx, |_| {}).textures_delta.free.contains(&old_id));
}
