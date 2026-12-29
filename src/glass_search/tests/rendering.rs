// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::theme::Palette;

#[test]
fn the_weighted_hint_wraps_and_recovers_immediately_on_delete_and_clear() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut query = String::new();
    let mut open = true;
    let label = "Find icons near here";
    let mut show = |events| {
        let mut clear = None;
        let out = ctx.run(raw(events), |ctx| {
            let result = GlassSearchOverlay::new("wrapped-hint")
                .horizontal_insets(84., 84.)
                .label(label)
                .show(ctx, &mut open, &mut query, |_, _| ())
                .unwrap();
            clear = result.clear.map(|r| r.rect.center());
        });
        (out, clear)
    };
    let hint_rows = |out: &egui::FullOutput| {
        out.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == label => Some(t.galley.rows.len()),
            _ => None,
        })
    };
    show(vec![]);
    let normal = hint_rows(&show(vec![]).0).unwrap();
    assert!(normal > 1);
    let (typed, _) = show(vec![Event::Text("x".into())]);
    assert_eq!(hint_rows(&typed), None);
    assert_eq!(hint_rows(&show(vec![key(Key::Backspace)]).0), Some(normal));
    let (_, clear) = show(vec![Event::Text("value".into())]);
    let pos = clear.unwrap();
    let pointer = |pressed| Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    };
    show(vec![Event::PointerMoved(pos), pointer(true)]);
    let (cleared, _) = show(vec![pointer(false)]);
    assert_eq!(hint_rows(&cleared), Some(normal));
    assert!(!cleared.shapes.iter().any(|s| matches!(&s.shape,
        egui::Shape::Text(t) if t.galley.text() == "value"
    )));
    assert!(query.is_empty());
}

#[test]
fn the_first_commit_reserves_the_clear_slot_for_text_and_native_ime() {
    let value = "Long search query ".repeat(6);
    for rtl in [false, true] {
        for input in [
            Event::Paste(value.clone()),
            Event::Ime(ImeEvent::Commit(value.clone())),
        ] {
            let ctx = Context::default();
            ctx.style_mut(|s| s.animation_time = 0.);
            let mut query = String::new();
            let mut open = true;
            let mut draw = |events| {
                let mut clear = None;
                let output = ctx.run(raw(events), |ctx| {
                    let result = GlassSearchOverlay::new("commit")
                        .right_to_left(rtl)
                        .show(ctx, &mut open, &mut query, |_, _| ())
                        .unwrap();
                    clear = result.clear.map(|r| r.rect);
                });
                let clip = output.shapes.iter().find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == value => Some(s.clip_rect),
                    _ => None,
                });
                (clear, clip, output.platform_output.ime)
            };
            draw(vec![]);
            draw(vec![]);
            let (button, clip, ime) = draw(vec![input]);
            let (button, clip, ime) = (button.unwrap(), clip.unwrap(), ime.unwrap());
            assert!(!clip.intersects(button));
            assert!(!ime.rect.intersects(button));
            let (_, settled, cursor) = draw(vec![]);
            assert_eq!(settled, Some(clip));
            assert_eq!(cursor.unwrap().cursor_rect, ime.cursor_rect);
        }
    }
}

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

#[test]
fn both_pills_capture_results_once_before_the_band_and_their_solid_fills() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut open = true;
    let mut query = String::new();
    let glass = TextureId::User(701);
    let band = TextureId::User(702);
    let capture = |ui: &Ui, texture: TextureId| egui::PaintCallback {
        rect: ui.max_rect().intersect(ui.clip_rect()),
        callback: Arc::new(texture),
    };
    let mut render = |offset, blur, ime| {
        let mut base = Color32::TRANSPARENT;
        let out = ctx.run(raw(vec![]), |ctx| {
            GlassSearchOverlay::new("source")
                .backdrop_texture(glass)
                .backdrop_capture(capture)
                .progressive_texture(band)
                .progressive_capture(capture)
                .scroll_offset(offset)
                .scroll_material_threshold(8.)
                .ime_inset(ime)
                .blur_enabled(blur)
                .show(ctx, &mut open, &mut query, |ui, _| {
                    base = Colors::of(ui).surface_container_high;
                    ui.painter().rect_filled(ui.max_rect(), 0., Color32::RED);
                });
        });
        out.shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.fill == Color32::RED => Some("results"),
                egui::Shape::Callback(cb) => {
                    let texture = *cb.callback.downcast_ref::<TextureId>()?;
                    assert_eq!(cb.rect.height(), 840. - ime);
                    Some(if texture == glass {
                        "source"
                    } else {
                        "band source"
                    })
                }
                egui::Shape::Mesh(m) if m.texture_id == band => Some("band"),
                egui::Shape::Path(p) if p.fill == base => Some("base"),
                egui::Shape::Mesh(m) if m.texture_id == glass => Some("glass"),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    render(0., true, 176.);
    assert_eq!(
        render(8., true, 176.),
        ["results", "band source", "band", "base", "base"]
    );
    for offset in [9., 10.] {
        assert_eq!(
            render(offset, true, 176.),
            [
                "results",
                "source",
                "band source",
                "band",
                "base",
                "glass",
                "base",
                "glass"
            ]
        );
    }
    assert_eq!(render(10., false, 176.), ["results", "base", "base"]);
    assert!(!render(10., true, 840.).contains(&"source"));
}

#[test]
fn moving_cancel_scales_one_icon_mask_after_its_invisible_delay() {
    let ctx = Context::default();
    let mut open = true;
    let mut query = String::new();
    let mut frame = |time| {
        let mut target = Rect::NOTHING;
        let mut progress = 0.;
        let out = ctx.run(
            RawInput {
                time: Some(time),
                ..raw(vec![])
            },
            |ctx| {
                let response = GlassSearchOverlay::new("moving action")
                    .show(ctx, &mut open, &mut query, |_, _| ())
                    .unwrap();
                target = response.cancel.rect;
                progress = response.progress;
            },
        );
        let icon = out.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Mesh(m) if target.contains(m.calc_bounds().center()) => {
                Some((m.texture_id, m.calc_bounds().width()))
            }
            _ => None,
        });
        (progress, icon)
    };
    frame(0.);
    assert!(frame(0.09).1.is_none());
    let moving = [frame(0.12), frame(0.18), frame(0.22)];
    let (texture, width) = frame(0.5).1.unwrap();
    for (progress, icon) in moving {
        let (id, scaled) = icon.unwrap();
        assert_eq!(id, texture);
        assert!((scaled - width * progress).abs() < 0.001);
    }
}

#[test]
fn steady_pills_reuse_float_shadows_and_middle_strokes_without_stale_uvs_or_tint() {
    let ctx = Context::default();
    let rect = Rect::from_min_size(pos2(20., 20.), vec2(200., 44.));
    let texture = TextureId::User(901);
    let render = |width, glass| {
        let out = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 420.))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    GlassSearchOverlay::new("lights")
                        .backdrop_texture(texture)
                        .pill(ui, rect, glass, Color32::WHITE);
                });
            },
        );
        let meshes = out
            .shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::Mesh(mesh) => Some(mesh),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(meshes.len(), 3);
        meshes
    };
    let path = crate::GlassShape::CAPSULE.contour(rect, false);
    for palette in [Palette::LIGHT, Palette::DARK] {
        palette.apply(&ctx);
        let full = render(320., 1.);
        assert_eq!(full[0].texture_id, texture);
        assert_eq!(
            *full[1],
            crate::GlassShadow::FLOAT.hollow_mesh(&path, 1., 1.)
        );
        assert_eq!(
            *full[2],
            crate::glass_effect::lighting(
                &path,
                rect,
                1.,
                1.,
                Some(crate::EdgeStroke::middle(palette.dark)),
                None,
            )
        );
        let fading = render(320., 0.5);
        assert!(fading[0].vertices.iter().all(|v| v.color.a() <= 128));
        let steady = render(320., 1.);
        assert!(full.iter().zip(&steady).all(|(a, b)| Arc::ptr_eq(a, b)));
        let wider = render(480., 1.);
        assert_ne!(full[0].vertices[0].uv, wider[0].vertices[0].uv);
        let weak = Arc::downgrade(&wider[2]);
        drop(wider);
        let _ = ctx.run(raw(vec![]), |_| {});
        assert!(weak.upgrade().is_none());
    }
}
