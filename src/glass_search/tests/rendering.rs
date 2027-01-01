// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::theme::Palette;

#[test]
fn clear_restarts_the_empty_caret_at_release_without_moving_the_ime() {
    for (released, blink) in [(1.65, true), (2.15, true), (2.15, false)] {
        let ctx = Context::default();
        Palette::LIGHT.apply(&ctx);
        ctx.style_mut(|s| {
            s.animation_time = 0.;
            s.visuals.text_cursor.blink = blink;
        });
        let mut query = String::new();
        let mut open = true;
        let mut draw = |delta, events| {
            let mut clear = None;
            let mut input = raw(events);
            input.time = Some(released + delta);
            let out = ctx.run(input, |ctx| {
                let r = GlassSearchOverlay::new("clear-blink")
                    .show(ctx, &mut open, &mut query, |_, _| ())
                    .unwrap();
                clear = r.clear.map(|r| r.rect.center());
            });
            let visible = out.shapes.iter().any(|s| matches!(&s.shape,
                egui::Shape::LineSegment { stroke, .. } if stroke.color == Palette::LIGHT.primary
            ));
            (
                visible,
                clear,
                out.platform_output.ime.map(|o| o.cursor_rect),
            )
        };
        draw(-0.4, vec![]);
        draw(-0.3, vec![]);
        let pos = draw(-0.2, vec![Event::Text("x".into())]).1.unwrap();
        let pointer = |pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        draw(-0.1, vec![Event::PointerMoved(pos), pointer(true)]);
        draw(0., vec![pointer(false)]);
        let (visible, clear, ime) = draw(0.05, vec![]);
        assert!(visible && clear.is_none() && ime.is_some());
        // An arrow at the start of an empty line changes no selection.
        assert!(draw(0.35, vec![key(Key::ArrowLeft)]).0);
        assert_eq!(draw(0.48, vec![]), (true, None, ime));
        assert_eq!(draw(0.60, vec![]), (!blink, None, ime));
        assert_eq!(draw(0.96, vec![]), (!blink, None, ime));
        assert_eq!(draw(1.05, vec![]), (true, None, ime));
        let (visible, clear, _) = draw(1.6, vec![Event::Ime(ImeEvent::Commit("米".into()))]);
        assert!(visible && clear.is_some());
        assert!(draw(1.7, vec![]).0);
        assert_eq!(query, "米");
    }
}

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
fn narrow_search_keeps_the_ime_inside_the_text_slot_and_resets_on_cancel() {
    for rtl in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut open = true;
        let mut query = String::new();
        let mut draw = |open: &mut bool, inset, events| {
            let mut result = None;
            let out = ctx.run(raw(events), |ctx| {
                result = GlassSearchOverlay::new("narrow ime")
                    .right_to_left(rtl)
                    .horizontal_insets(inset, inset)
                    .show(ctx, open, &mut query, |_, q| q.to_owned());
            });
            (result.unwrap(), out.platform_output.ime)
        };
        draw(&mut open, 0., vec![]);
        draw(&mut open, 0., vec![]);
        let (_, wide) = draw(&mut open, 0., vec![Event::Paste("Long query ".repeat(8))]);
        let (tight, ime) = draw(&mut open, 115., vec![]);
        let ime = ime.unwrap();
        // 112 minus two 16 dp pads, two 8 dp gaps and the 28/24 dp icons.
        let field = tight.field.rect;
        assert_eq!(field.width(), 112.);
        assert!(tight.field.has_focus());
        assert_eq!(ime.rect.width(), 12.);
        assert_eq!(ime.rect.left() - field.left(), if rtl { 48. } else { 52. });
        assert!(ime.rect.expand(1.).contains(ime.cursor_rect.center()));
        assert!(!ime.rect.intersects(tight.clear.unwrap().rect));
        let (_, settled) = draw(&mut open, 115., vec![]);
        assert_eq!(settled.unwrap().cursor_rect, ime.cursor_rect);
        assert_eq!(ctx.read_response(tight.field.id).unwrap().rect, field);
        let (restored, ime) = draw(&mut open, 0., vec![]);
        assert_eq!(ime.unwrap().cursor_rect, wide.unwrap().cursor_rect);
        restored.cancel.request_focus();
        let (_, ime) = draw(&mut open, 115., vec![key(Key::Enter)]);
        assert!(!open && ime.is_none() && !restored.cancel.has_focus());
        open = true;
        draw(&mut open, 115., vec![]);
        let (fresh, ime) = draw(&mut open, 115., vec![]);
        assert!(fresh.field.has_focus() && fresh.inner.is_empty() && fresh.clear.is_none());
        assert_eq!(ime.unwrap().rect.width(), 44.);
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
fn constrained_icons_keep_their_height_before_fitting_and_layer_scaling() {
    for rtl in [false, true] {
        let overlay = GlassSearchOverlay::new("tight icons")
            .horizontal_insets(190., 194.)
            .right_to_left(rtl)
            .backdrop_texture(TextureId::User(928))
            .stroke(false)
            .shadow(false);
        let rect = Rect::from_min_size(pos2(20., 20.), vec2(44., 44.));
        let (lens, text, _) = overlay.editor_parts(rect, false, 1.25);
        assert_eq!(lens.size(), vec2(12., 28.));
        assert_eq!(text.width(), 0.);
        let ctx = Context::default();
        let screen = raw(vec![]).screen_rect.unwrap();
        let (field, full) = overlay.rectangles(screen, 1., 1.);
        assert_eq!(field.width(), 0.);
        assert_eq!(full, Rect::from_min_size(pos2(202., 4.), vec2(12., 44.)));
        let mut previous = None;
        for progress in [0.5, 1.] {
            let (_, target) = overlay.rectangles(screen, progress, 1.);
            let shift = 66. * (1. - progress) * if rtl { -1. } else { 1. };
            assert_eq!(target.center(), full.center() + vec2(shift, 0.));
            assert_eq!(target.size(), full.size() * progress);
            let out = ctx.run(raw(vec![]), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let hit = button(ui, target, Id::new("cancel"), "Cancel");
                    let colors = Colors::of(ui);
                    overlay.paint_cancel(
                        ui,
                        &hit,
                        Sample {
                            progress,
                            cancel: 1.,
                            ..Sample::default()
                        },
                        1.,
                        &colors,
                    );
                });
            });
            let (texture, bounds) = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Mesh(m) if matches!(m.texture_id, TextureId::Managed(_)) => {
                        Some((m.texture_id, m.calc_bounds()))
                    }
                    _ => None,
                })
                .unwrap();
            assert_eq!(
                bounds,
                Rect::from_center_size(target.center(), Vec2::splat(12. * progress))
            );
            if let Some(first) = previous.replace(texture) {
                assert_eq!(texture, first);
            }
        }
    }
}

#[test]
fn clear_slot_rounds_the_layout_offset_before_the_header_translation() {
    let scale = 1.75;
    let overlay = GlassSearchOverlay::new("fractional").top_inset(20.);
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(720., 1563.) / scale);
    for progress in [0.5, 1.] {
        let (field, _) = overlay.rectangles(screen, progress, scale);
        let (_, _, clear) = overlay.editor_parts(field, true, scale);
        // A 77 px row centers its 42 px clear button 18 px from the top.
        assert!(((clear.top() - field.top()) * scale - 18.).abs() < 0.001);
        assert!((clear.height() * scale - 42.).abs() < 0.001);
    }
}

#[test]
fn compressed_clear_keeps_the_full_button_height_and_action_label() {
    for rtl in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut open = true;
        let mut query = String::new();
        let mut frame = |events| {
            let mut result = None;
            let output = ctx.run(raw(events), |ctx| {
                result = GlassSearchOverlay::new("tight clear")
                    .horizontal_insets(131., 131.)
                    .right_to_left(rtl)
                    .label("Find")
                    .show(ctx, &mut open, &mut query, |_, q| q.to_owned());
            });
            (result.unwrap(), output)
        };
        let changed = |out: &egui::FullOutput, from: &str, to: &str| {
            out.platform_output.events.iter().any(|event| {
                matches!(event,
                egui::output::OutputEvent::ValueChanged(info) if info.enabled
                && info.typ == WidgetType::TextEdit
                && info.prev_text_value.as_deref() == Some(from)
                && info.current_text_value.as_deref() == Some(to))
            })
        };
        frame(vec![]);
        let (empty, _) = frame(vec![]);
        assert!(empty.field.has_focus() && empty.inner.is_empty());
        let (typed, output) = frame(vec![Event::Ime(ImeEvent::Commit("米".into()))]);
        assert_eq!(typed.inner, "米");
        assert!(typed.field.has_focus() && changed(&output, "", "米"));
        let field = typed.field.rect;
        let target = typed.clear.unwrap().rect;
        // 80 dp minus two 16 dp pads, the 28 dp icon and an 8 dp gap.
        assert_eq!(field.width(), 80.);
        assert_eq!(target.size(), vec2(12., 24.));
        assert_eq!(
            target.center(),
            field.center() + vec2(if rtl { -18. } else { 18. }, 0.)
        );
        let glyph = Rect::from_min_size(target.min + vec2(0., 2.), Vec2::splat(12.));
        assert!(output.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Mesh(m) if m.calc_bounds() == glyph)));
        // Tap below the reduced glyph, still inside the 24 dp button.
        let pos = target.center() + vec2(0., 10.);
        let pointer = |pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        frame(vec![Event::PointerMoved(pos), pointer(true)]);
        let (cleared, output) = frame(vec![pointer(false)]);
        assert!(cleared.inner.is_empty() && cleared.field.has_focus());
        assert!(changed(&output, "米", ""));
        assert!(
            output
                .platform_output
                .events
                .iter()
                .any(|event| matches!(event,
            egui::output::OutputEvent::Clicked(info) if info.label.as_deref() == Some("Clear")))
        );
        let (idle, out) = frame(vec![]);
        assert!(idle.field.has_focus() && idle.clear.is_none() && idle.inner.is_empty());
        assert!(out.platform_output.ime.is_some());
    }
}

#[test]
fn cancel_exit_releases_the_filter_band_and_results_capture_at_their_own_boundaries() {
    const PILLS: TextureId = TextureId::User(950);
    const BAND: TextureId = TextureId::User(951);
    const FILTER: TextureId = TextureId::User(952);
    let ctx = Context::default();
    let mut query = String::new();
    let mut open = true;
    let capture = |ui: &Ui, texture: TextureId| egui::PaintCallback {
        rect: ui.max_rect().intersect(ui.clip_rect()),
        callback: Arc::new(texture),
    };
    let mut draw = |time, events, inset| {
        let mut result = None;
        let output = ctx.run(
            RawInput {
                time: Some(time),
                ..raw(events)
            },
            |ctx| {
                result = GlassSearchOverlay::new("exit sources")
                    .scroll_offset(12.)
                    .ime_inset(inset)
                    .backdrop_texture(PILLS)
                    .backdrop_capture(capture)
                    .progressive_texture(BAND)
                    .progressive_capture(capture)
                    .foreground_filter(|painter, slot, rect, alpha, radius| {
                        assert!(alpha > 0. && alpha < 1. && radius > 0.);
                        painter.set(
                            slot,
                            egui::Shape::Callback(egui::PaintCallback {
                                rect,
                                callback: Arc::new(FILTER),
                            }),
                        );
                    })
                    .show(ctx, &mut open, &mut query, |ui, text| {
                        assert_eq!(ui.max_rect().height(), 840. - inset);
                        (ui.is_enabled(), text.to_owned())
                    });
            },
        );
        let markers = output
            .shapes
            .iter()
            .filter_map(|entry| {
                let egui::Shape::Callback(cb) = &entry.shape else {
                    return None;
                };
                let texture = *cb.callback.downcast_ref::<TextureId>()?;
                if texture != FILTER {
                    assert_eq!(cb.rect.height(), 840. - inset);
                }
                Some(texture)
            })
            .collect::<Vec<_>>();
        (result, markers)
    };
    draw(0., vec![], 176.);
    let (ready, markers) = draw(0.5, vec![Event::Text("old".into())], 176.);
    assert_eq!(markers, [PILLS, BAND]);
    let pos = ready.unwrap().cancel.rect.center();
    let pointer = |pressed| Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    };
    draw(0.55, vec![Event::PointerMoved(pos), pointer(true)], 176.);
    draw(0.60, vec![pointer(false)], 176.);
    // The results remain mounted and disabled while the keyboard leaves.
    let (start, markers) = draw(0.64, vec![Event::Text("ignored".into())], 96.);
    let start = start.unwrap();
    assert_eq!(start.inner, (false, String::new()));
    assert_eq!(markers, [PILLS, BAND]);
    let (moving, markers) = draw(0.69, vec![], 0.);
    assert_eq!(markers, [PILLS, BAND, FILTER]);
    assert!(moving.unwrap().field.rect.width() > start.field.rect.width());
    // The 100 ms band and 150 ms Cancel fade finish before the geometry.
    let (tail, markers) = draw(0.84, vec![], 0.);
    assert!(!tail.unwrap().inner.0);
    assert_eq!(markers, [PILLS]);
    let (gone, markers) = draw(1.06, vec![], 0.);
    assert!(gone.is_none() && markers.is_empty());
    assert!(!open && query.is_empty());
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

#[test]
fn search_pill_overrides_invalidate_the_mesh_cache_and_keep_boolean_defaults() {
    use crate::{EdgeBlendMode, EdgeStroke, GlassShadow, GlassShape};
    let ctx = Context::default();
    Palette::LIGHT.apply(&ctx);
    let rect = Rect::from_min_size(pos2(20., 32.), vec2(182., 44.));
    let texture = TextureId::User(925);
    let draw = |overlay: GlassSearchOverlay<'_>| {
        let out = ctx.run(raw(vec![]), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                overlay.pill(ui, rect, 1., Color32::WHITE);
            });
        });
        out.shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::Mesh(m) => Some(m),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let pill = || GlassSearchOverlay::new("search-styles").backdrop_texture(texture);
    let path = GlassShape::CAPSULE.contour(rect, false);
    let mut light = EdgeStroke::middle(false);
    light.primary.color = Color32::RED;
    let raised = GlassShadow {
        offset: vec2(6., 15.),
        dispersion: 0.8,
        ..GlassShadow::REGULAR
    };
    let custom = |light, shadow| {
        pill()
            .stroke(false)
            .shadow(false)
            .edge_stroke(light)
            .shadow_style(shadow)
    };
    let first = draw(custom(light, raised));
    assert_eq!(first.len(), 3);
    assert_eq!(*first[0], raised.mesh(&path, 1., 1.));
    assert_eq!(first[1].texture_id, texture);
    assert_eq!(
        *first[2],
        crate::glass_effect::lighting(&path, rect, 1., 1., Some(light), None)
    );
    let same = draw(custom(light, raised));
    assert!(first.iter().zip(&same).all(|(a, b)| Arc::ptr_eq(a, b)));
    light.primary.x = 0.9;
    let moved = draw(custom(light, raised));
    assert_ne!(first[2].vertices, moved[2].vertices);
    let soft = draw(custom(
        light,
        GlassShadow {
            dispersion: 0.35,
            ..raised
        },
    ));
    assert_ne!(moved[0].vertices, soft[0].vertices);
    let over = draw(custom(light, raised).stroke_blend_mode(EdgeBlendMode::SrcOver));
    assert!(moved[2].vertices.iter().all(|v| v.color.a() == 0));
    assert!(over[2].vertices.iter().any(|v| v.color.a() > 0));
    assert_eq!(
        draw(custom(light, raised).stroke(false).shadow(false)).len(),
        1
    );
    assert_eq!(draw(pill().edge_stroke(None).shadow_style(None)).len(), 1);
    assert_eq!(
        draw(custom(light, raised).stroke(true).shadow(true)),
        draw(pill())
    );
}

#[test]
fn displaced_search_shadows_sit_behind_both_scroll_fills_and_the_glass() {
    use egui::Shape;
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let texture = TextureId::User(926);
    let style = crate::GlassShadow {
        color: Color32::GREEN,
        ..crate::GlassShadow::HIGH
    };
    let mut open = true;
    let mut query = String::new();
    let mut draw = || {
        ctx.run(raw(vec![]), |ctx| {
            let _ = GlassSearchOverlay::new("both-pills")
                .backdrop_texture(texture)
                .scroll_material_threshold(5.)
                .scroll_offset(20.)
                .shadow_style(style)
                .edge_stroke(crate::EdgeStroke::big(false))
                .show(ctx, &mut open, &mut query, |_, _| ());
        })
    };
    draw();
    let out = draw();
    let mut count = 0;
    for (i, entry) in out.shapes.iter().enumerate() {
        if matches!(&entry.shape, Shape::Mesh(m) if m.texture_id == texture) {
            count += 1;
            assert!(matches!(&out.shapes[i - 2].shape, Shape::Mesh(m)
                if m.vertices.iter().any(|v| v.color == Color32::GREEN)));
            assert!(matches!(&out.shapes[i - 1].shape, Shape::Path(_)));
            assert!(matches!(&out.shapes[i + 1].shape, Shape::Mesh(m)
                if m.vertices.iter().any(|v| v.color.r() > 0 && v.color.a() == 0)));
        }
    }
    assert_eq!(count, 2);
}

#[test]
fn cancel_filter_covers_the_scaled_custom_shadow_without_expanding_input() {
    let ctx = Context::default();
    let shadow = crate::GlassShadow {
        offset: vec2(36., -18.),
        radius: 45.,
        ..crate::GlassShadow::FLOAT
    };
    let target = Rect::from_min_size(pos2(80., 100.), Vec2::splat(22.));
    let out = ctx.run(raw(vec![]), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            let hit = ui.interact(target, Id::new("hit"), Sense::click());
            let colors = Colors::of(ui);
            GlassSearchOverlay::new("filter-bounds")
                .backdrop_texture(TextureId::User(927))
                .shadow_style(shadow)
                .foreground_filter(|p, _, rect, _, _| {
                    p.ctx().data_mut(|d| d.insert_temp(Id::new("bounds"), rect));
                })
                .paint_cancel(
                    ui,
                    &hit,
                    Sample {
                        progress: 0.5,
                        cancel: 0.4,
                        ..Sample::default()
                    },
                    1.,
                    &colors,
                );
            assert_eq!(hit.interact_rect, target);
        });
    });
    let expanded = target.translate(vec2(6., -3.)).expand(7.5);
    assert_eq!(
        ctx.data(|d| d.get_temp::<Rect>(Id::new("bounds"))),
        Some(expanded)
    );
    let full = Rect::from_center_size(target.center(), Vec2::splat(44.));
    let path = crate::GlassShape::CAPSULE.contour(full, false);
    let mut expected = shadow.mesh(&path, 1., 1.);
    for v in &mut expected.vertices {
        v.pos = target.center() + (v.pos - target.center()) * 0.5;
    }
    assert!(
        out.shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Mesh(m) if **m == expected))
    );
}

#[test]
fn both_scrolled_search_pills_reuse_the_themed_default_edges_at_fractional_density() {
    use crate::{EdgeStroke, GlassShadow};
    let ctx = Context::default();
    let texture = TextureId::User(936);
    let mut query = String::new();
    let mut open = true;
    for palette in [Palette::LIGHT, Palette::DARK] {
        palette.apply(&ctx);
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut render = |offset, explicit| {
            let mut input = raw(vec![]);
            input
                .viewports
                .entry(input.viewport_id)
                .or_default()
                .native_pixels_per_point = Some(1.75);
            let output = ctx.run(input, |ctx| {
                let mut overlay = GlassSearchOverlay::new("scroll lights")
                    .backdrop_texture(texture)
                    .scroll_material_threshold(0.)
                    .scroll_offset(offset);
                if explicit {
                    overlay = overlay
                        .edge_stroke(EdgeStroke::middle(palette.dark))
                        .shadow_style(GlassShadow::FLOAT);
                }
                overlay.show(ctx, &mut open, &mut query, |_, _| ()).unwrap();
            });
            output
                .shapes
                .windows(3)
                .filter_map(|items| {
                    let egui::Shape::Mesh(face) = &items[0].shape else {
                        return None;
                    };
                    if face.texture_id != texture {
                        return None;
                    }
                    let egui::Shape::Mesh(shadow) = &items[1].shape else {
                        panic!("missing Float shadow")
                    };
                    let egui::Shape::Mesh(edge) = &items[2].shape else {
                        panic!("missing Middle stroke")
                    };
                    assert!(shadow.vertices.iter().any(|v| v.color.a() > 0));
                    assert!(edge.vertices.iter().all(|v| v.color.a() == 0));
                    assert!(edge.vertices.iter().any(|v| v.color.r() > 0));
                    Some([face.clone(), shadow.clone(), edge.clone()])
                })
                .collect::<Vec<_>>()
        };
        // GlassPage's empty results never cross the threshold.
        assert!(render(0., false).is_empty());
        let first = render(12., false);
        assert_eq!(first.len(), 2);
        let next = render(24., false);
        assert_eq!(next.len(), 2);
        for (a, b) in first.iter().flatten().zip(next.iter().flatten()) {
            assert!(Arc::ptr_eq(a, b));
        }
        assert_eq!(first, render(24., true));
        assert!(render(0., false).is_empty());
    }
}
