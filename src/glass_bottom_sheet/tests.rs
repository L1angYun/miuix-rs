// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput, epaint::Primitive, pos2, vec2};

fn raw(events: Vec<Event>) -> RawInput {
    RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 600.))),
        events,
        ..Default::default()
    }
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    }
}

fn escape() -> Event {
    Event::Key {
        key: Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

struct Scene {
    ctx: Context,
    open: bool,
    allow: bool,
    nested: bool,
    back: f32,
}

impl Scene {
    fn new() -> Self {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let mut scene = Self {
            ctx,
            open: true,
            allow: true,
            nested: true,
            back: 0.,
        };
        scene.frame(vec![]);
        scene.frame(vec![]);
        scene
    }

    fn frame(&mut self, events: Vec<Event>) -> GlassBottomSheetResponse<Rect> {
        let mut result = None;
        let _ = self.ctx.run(raw(events), |ctx| {
            result = Some(
                GlassBottomSheet::new("test")
                    .title("Downloads")
                    .allow_dismiss(self.allow)
                    .enable_nested_scroll(self.nested)
                    .back_progress(self.back)
                    .show(ctx, &mut self.open, |ui| {
                        let button = ui.button("Close");
                        if button.clicked() {
                            ui.close();
                        }
                        ui.add_space(220.);
                        button.rect
                    }),
            );
        });
        result.unwrap()
    }

    fn click(&mut self, pos: Pos2) -> GlassBottomSheetResponse<Rect> {
        self.frame(vec![Event::PointerMoved(pos), button(pos, true)]);
        self.frame(vec![button(pos, false)])
    }
}

#[test]
fn measured_width_and_padding_and_explicit_close_on_a_locked_sheet() {
    let mut scene = Scene::new();
    scene.allow = false;
    let r = scene.frame(vec![]);
    let panel = r.rect.unwrap();
    let close = r.inner.unwrap();
    assert_eq!(panel.width(), 640.);
    assert_eq!(panel.bottom(), 600.);
    assert_eq!(close.left() - panel.left(), 12.);
    assert!(!scene.click(pos2(5., 5.)).dismiss_requested);
    assert!(!scene.frame(vec![escape()]).dismiss_requested);
    let closed = scene.click(close.center());
    assert!(closed.dismiss_requested && closed.finished && !scene.open);
    assert!(!scene.frame(vec![]).finished);
}

#[test]
fn closing_blocks_input_but_keeps_the_row_and_header_inks() {
    for overlay in [false, true] {
        let ctx = Context::default();
        for frame in 0..=4 {
            let closing = frame == 4;
            ctx.style_mut(|style| style.animation_time = if closing { 0.2 } else { 0. });
            let mut open = !closing;
            let mut input = raw(vec![]);
            input.time = Some(f64::from(frame) * 0.05);
            let output = ctx.run(input, |ctx| {
                GlassBottomSheet::new("exit-ink")
                    .progressive_blur(overlay)
                    .start_action(|ui| {
                        let icon = crate::GlassIconButton::custom("Close", |ui| {
                            ui.painter().circle_filled(
                                ui.max_rect().center(),
                                5.,
                                ui.visuals().text_color(),
                            );
                        })
                        .content_color(Color32::GREEN);
                        let response = ui.add(icon);
                        if frame >= 3 {
                            assert_eq!(response.enabled(), !closing);
                        }
                    })
                    .show(ctx, &mut open, |ui| {
                        let row = crate::Preference::new("Setting")
                            .title_color(crate::BasicComponentColors::new(
                                Color32::RED,
                                Color32::GRAY,
                            ))
                            .clickable()
                            .show(ui, |_| {});
                        if frame >= 3 {
                            assert_eq!(row.response.enabled(), !closing);
                        }
                        ui.add_space(200.);
                    });
            });
            if frame >= 3 {
                let jobs = ctx.tessellate(output.shapes, output.pixels_per_point);
                for ink in [Color32::RED, Color32::GREEN] {
                    assert!(
                        jobs.iter().any(|job| matches!(&job.primitive,
                            Primitive::Mesh(m) if m.vertices.iter().any(|v| v.color == ink)
                        )),
                        "overlay={overlay} closing={closing} missing {ink:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn outside_click_and_escape_dismiss_once() {
    for keyboard in [true, false] {
        let mut scene = Scene::new();
        let closed = if keyboard {
            scene.frame(vec![escape()])
        } else {
            scene.click(pos2(5., 5.))
        };
        assert!(closed.dismiss_requested && closed.finished && !scene.open);
        let hidden = scene.frame(vec![]);
        assert!(!hidden.finished && hidden.rect.is_none());
    }
}

#[test]
fn handle_drag_obeys_damping_and_nested_scroll_policy() {
    for (body, nested, allow, dismissed) in [
        (false, false, true, true),
        (false, true, false, false),
        (true, false, true, false),
        (true, true, true, true),
    ] {
        let mut scene = Scene::new();
        scene.nested = nested;
        scene.allow = allow;
        let panel = scene.frame(vec![]).rect.unwrap();
        let pos = panel.center_top() + vec2(0., if body { 100. } else { 12. });
        scene.frame(vec![Event::PointerMoved(pos), button(pos, true)]);
        let dest = pos + vec2(0., 160.);
        let dragged = scene.frame(vec![Event::PointerMoved(dest)]).rect.unwrap();
        let delta = if body && !nested {
            0.
        } else if allow {
            160.
        } else {
            16.
        };
        assert!((dragged.top() - panel.top() - delta).abs() < 1.);
        let released = scene.frame(vec![button(dest, false)]);
        assert_eq!(released.dismiss_requested, dismissed);
        assert_eq!(scene.open, !dismissed);
    }
}

#[test]
fn predictive_back_cancels_and_closing_can_be_reversed() {
    let mut scene = Scene::new();
    let baseline = scene.frame(vec![]).rect.unwrap();
    scene.ctx.style_mut(|s| s.animation_time = 0.15);
    scene.back = 0.5;
    let preview = scene.frame(vec![]).rect.unwrap();
    assert!((preview.top() - baseline.top() - baseline.height() * 0.5).abs() < 1.);
    scene.back = 0.;
    for _ in 0..16 {
        assert!(!scene.frame(vec![]).finished);
    }
    assert_eq!(scene.frame(vec![]).rect, Some(baseline));
    scene.open = false;
    let exiting = scene.frame(vec![]);
    assert!(exiting.inner.is_some() && !exiting.finished);
    scene.open = true;
    for _ in 0..60 {
        assert!(!scene.frame(vec![]).finished);
    }
    assert_eq!(scene.frame(vec![]).rect, Some(baseline));
    scene.open = false;
    let finishes = (0..80).filter(|_| scene.frame(vec![]).finished).count();
    assert_eq!(finishes, 1);
}

#[test]
fn progressive_header_samples_the_body_then_paints_the_pinned_action() {
    const PANEL: TextureId = TextureId::User(51);
    const BAND: TextureId = TextureId::User(52);
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut open = true;
    let mut action = Rect::NOTHING;
    for pass in 0..5 {
        let events = match pass {
            3 => vec![
                Event::PointerMoved(action.center()),
                button(action.center(), true),
            ],
            4 => vec![button(action.center(), false)],
            _ => vec![],
        };
        let out = ctx.run(raw(events), |ctx| {
            let result = GlassBottomSheet::new("scroll")
                .title("Photos")
                .progressive_blur(true)
                .backdrop_texture(PANEL)
                .progressive_texture(BAND)
                .progressive_capture(|ui, texture| egui::PaintCallback {
                    rect: ui.min_rect(),
                    callback: std::sync::Arc::new(texture),
                })
                .scroll_offset(if pass == 0 { 0. } else { 1. })
                .header_bottom_content(|ui| ui.add_space(12.))
                .end_action(|ui| {
                    let button = ui.button("Done");
                    action = button.rect;
                    if button.clicked() {
                        ui.close();
                    }
                })
                .show(ctx, &mut open, |ui| {
                    let (body, _) = ui.allocate_exact_size(vec2(30., 30.), egui::Sense::hover());
                    ui.painter().rect_filled(body, 0., Color32::RED);
                    ui.add_space(800.);
                    body
                });
            if pass == 2 {
                assert_eq!(
                    result.inner.unwrap().top() - result.rect.unwrap().top(),
                    98.
                );
            }
        });
        if pass == 2 {
            let jobs = ctx.tessellate(out.shapes, out.pixels_per_point);
            let band = jobs.iter().position(|job| {
                matches!(&job.primitive, Primitive::Mesh(mesh) if mesh.texture_id == BAND)
            }).unwrap();
            assert!(
                matches!(&jobs[band - 1].primitive, Primitive::Callback(marker)
                if marker.callback.downcast_ref::<TextureId>() == Some(&BAND))
            );
            let meshes: Vec<_> = jobs
                .iter()
                .filter_map(|job| match &job.primitive {
                    Primitive::Mesh(m) => Some(m),
                    _ => None,
                })
                .collect();
            let panel = meshes.iter().position(|m| m.texture_id == PANEL).unwrap();
            let body = meshes
                .iter()
                .position(|m| m.vertices.iter().any(|v| v.color == Color32::RED))
                .unwrap();
            let header = meshes.iter().position(|m| m.texture_id == BAND).unwrap();
            let height = meshes[header].calc_bounds().height();
            // The mesh's antialiasing fringe adds half a pixel at each edge.
            assert!((height - (98. + 18.)).abs() <= 1.1, "{height}");
            assert!(panel < body && body < header && header + 1 < meshes.len());
        }
    }
    assert!(!open);
}

#[test]
fn progressive_header_has_separate_linear_fades_and_sleeps_when_idle() {
    const BAND: TextureId = TextureId::User(202);
    let ctx = Context::default();
    let frame = |time, scroll, mut open| {
        let mut first = None;
        let mut last = None;
        let mut below = None;
        let mut input = raw(vec![]);
        input.time = Some(time);
        let out = ctx.run(input, |ctx| {
            GlassBottomSheet::new("header-motion")
                .title("Photos")
                .progressive_blur(true)
                .backdrop_texture(TextureId::User(201))
                .progressive_texture(BAND)
                .scroll_offset(scroll)
                .start_action(|ui| first = Some(GlassBottomSheet::header_material_progress(ui)))
                .end_action(|ui| last = Some(GlassBottomSheet::header_material_progress(ui)))
                .header_bottom_content(|ui| {
                    below = Some(GlassBottomSheet::header_material_progress(ui));
                })
                .show(ctx, &mut open, |ui| {
                    assert_eq!(GlassBottomSheet::header_material_progress(ui), 1.);
                    ui.add_space(220.);
                });
        });
        assert_eq!(first, last);
        assert_eq!(first, below);
        let alpha = out.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Mesh(mesh) if mesh.texture_id == BAND => {
                mesh.vertices.iter().map(|v| v.color.a()).max()
            }
            _ => None,
        });
        let repaint = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        (first, alpha, repaint.is_zero())
    };
    ctx.style_mut(|style| style.animation_time = 0.);
    frame(0., 0., true);
    frame(0.1, 0., true);
    ctx.style_mut(|style| style.animation_time = 0.2);
    assert_eq!(frame(1., 0.5, true).0, Some(0.));
    assert_eq!(frame(1.1, 1., true).0, Some(0.));
    let (buttons, band, moving) = frame(1.15, 1., true);
    assert!(moving && (buttons.unwrap() - 0.05 / 0.35).abs() < 0.001);
    assert!(matches!(band, Some(127..=128)));
    let (buttons, band, _) = frame(1.2, 1., true);
    assert_eq!(band, Some(255));
    assert!((buttons.unwrap() - 0.1 / 0.35).abs() < 0.001);
    // Reverse in flight. Each tween starts from its own current value.
    let reversed = frame(1.2, 0., true);
    assert_eq!(reversed.0, buttons);
    let (buttons, band, _) = frame(1.25, 0., true);
    assert!((buttons.unwrap() - (0.1 / 0.35) * (1. - 0.05 / 0.35)).abs() < 0.001);
    assert!(matches!(band, Some(127..=128)));
    frame(1.6, 0., true);
    frame(1.7, 0., true);
    assert_eq!(frame(1.8, 0., true), (Some(0.), None, false));
    frame(2., 1., true);
    frame(2.4, 1., true);
    frame(2.5, 1., true);
    assert_eq!(frame(2.6, 1., true), (Some(1.), Some(255), false));
    // A completed exit discards both fades, including with saved scroll.
    ctx.style_mut(|style| style.animation_time = 0.);
    assert_eq!(frame(2.7, 1., false).0, None);
    ctx.style_mut(|style| style.animation_time = 0.2);
    assert_eq!(frame(2.8, 1., true).0, Some(0.));
}

#[test]
fn desktop_sheet_measures_header_parts_on_the_pixel_grid_and_preserves_body_width() {
    use egui::scroll_area::ScrollBarVisibility;

    for density in [1., 1.25, 1.5, 1.75, 2.625] {
        for progressive in [false, true] {
            let ctx = crate::typography::test_metrics_context(true);
            ctx.style_mut(|style| {
                style.animation_time = 0.;
                style.spacing.scroll = egui::style::ScrollStyle::solid();
            });
            let mut input = raw(vec![]);
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(density);
            let mut open = true;
            let mut tabs = 0.;
            let mut bounds = Rect::NOTHING;
            let mut body = Rect::NOTHING;
            for _ in 0..3 {
                let _ = ctx.run(input.clone(), |ctx| {
                    let response = GlassBottomSheet::new("desktop-header")
                        .inside_margin(Vec2::ZERO)
                        .backdrop_texture(TextureId::User(207))
                        .progressive_texture(TextureId::User(208))
                        .progressive_blur(progressive)
                        .body_scroll_id(0)
                        .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
                        .title("Downloads")
                        .start_action(|ui| {
                            ui.add(crate::GlassIconButton::new(crate::Symbol::Close, "Close"));
                        })
                        .header_bottom_content(|ui| {
                            assert!(crate::typography::uses_platform_metrics(ui));
                            tabs = ui.cursor().top();
                            ui.add_space(52.);
                        })
                        .show(ctx, &mut open, |ui| {
                            ui.add_space(1600.);
                            BottomSheet::body_viewport(ui).unwrap()
                        });
                    bounds = response.rect.unwrap();
                    body = response.inner.unwrap();
                });
            }
            let expected = [24., 6., GlassBottomSheetDefaults::BUTTON_SIZE, 12.]
                .map(|height| (height * density).round())
                .into_iter()
                .sum::<f32>()
                / density;
            // Four independently placed boxes can each lose half an egui grid step.
            assert!((tabs - bounds.top() - expected).abs() <= 2. * egui::emath::GUI_ROUNDING);
            assert_eq!(body.width(), bounds.width());
        }
    }
}

#[test]
fn stacked_header_has_resting_buttons_and_disposes_the_floating_transition() {
    use crate::{GlassIconButton, Symbol};
    const PANEL: TextureId = TextureId::User(207);
    const BAND: TextureId = TextureId::User(208);
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let frame = |time, progressive, expected: f32| {
        let mut input = raw(vec![]);
        input.time = Some(time);
        let mut open = true;
        let mut inset = 0.;
        let mut action = Rect::NOTHING;
        let output = ctx.run(input, |ctx| {
            let check = |ui: &Ui| {
                assert!((GlassBottomSheet::header_material_progress(ui) - expected).abs() < 0.001);
                assert_eq!(
                    crate::sheets::header_material(ui).unwrap().backdrop,
                    Some(PANEL)
                );
            };
            let result = GlassBottomSheet::new("switch-header")
                .title("Photos")
                .backdrop_texture(PANEL)
                .progressive_texture(BAND)
                .progressive_blur(progressive)
                .scroll_offset(1.)
                .start_action(|ui| {
                    check(ui);
                    action = ui.add(GlassIconButton::new(Symbol::Close, "Close")).rect;
                })
                .end_action(|ui| check(ui))
                .header_bottom_content(|ui| {
                    check(ui);
                    ui.add_space(12.);
                })
                .show(ctx, &mut open, |ui| {
                    assert!(crate::sheets::header_material(ui).is_none());
                    assert_eq!(GlassBottomSheet::header_material_progress(ui), 1.);
                    let top = ui.cursor().top();
                    ui.add_space(200.);
                    top
                });
            inset = result.inner.unwrap() - result.rect.unwrap().top();
        });
        assert_eq!(inset, 24. + 6. + 44. + 12. + 12.);
        let jobs = ctx.tessellate(output.shapes, output.pixels_per_point);
        jobs.iter().find_map(|job| match &job.primitive {
            Primitive::Mesh(mesh)
                if mesh.texture_id == PANEL && action.contains(mesh.calc_bounds().center()) =>
            {
                mesh.vertices.iter().map(|v| v.color.a()).max()
            }
            _ => None,
        })
    };
    assert_eq!(frame(0., false, 0.), None);
    assert_eq!(frame(0.1, true, 1.), Some(255));
    ctx.style_mut(|style| style.animation_time = 0.2);
    assert_eq!(frame(0.2, false, 0.), None);
    // Enabling the overlay again starts a fresh 350 ms material fade.
    assert_eq!(frame(0.3, true, 0.), None);
    assert!(matches!(frame(0.475, true, 0.5), Some(127..=128)));
    assert_eq!(frame(0.7, true, 1.), Some(255));
}

#[test]
fn stacked_header_tabs_prefer_the_sheet_scene_and_fall_back_to_their_own() {
    const PANEL: TextureId = TextureId::User(209);
    const TABS: TextureId = TextureId::User(210);
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    for backdrop in [Some(PANEL), None] {
        let mut row = Rect::NOTHING;
        let mut open = true;
        let mut selection = 0;
        let out = ctx.run(raw(vec![]), |ctx| {
            let mut sheet = GlassBottomSheet::new("header-tabs");
            if let Some(texture) = backdrop {
                sheet = sheet.backdrop_texture(texture);
            }
            sheet
                .header_bottom_content(|ui| {
                    row = ui
                        .add(
                            crate::GlassTabRow::new(&mut selection, &["A", "B"])
                                .segmented(true)
                                .backdrop_texture(TABS),
                        )
                        .rect;
                })
                .show(ctx, &mut open, |ui| ui.add_space(200.));
        });
        let jobs = ctx.tessellate(out.shapes, out.pixels_per_point);
        let texture = jobs.iter().find_map(|job| match &job.primitive {
            Primitive::Mesh(mesh)
                if matches!(mesh.texture_id, TextureId::User(_))
                    && row.contains(mesh.calc_bounds().center()) =>
            {
                Some(mesh.texture_id)
            }
            _ => None,
        });
        assert_eq!(texture, backdrop.or(Some(TABS)));
    }
}

#[test]
fn band_uses_surface_container_only_with_a_live_scene() {
    use egui::Shape;
    const PANEL: TextureId = TextureId::User(211);
    const BAND: TextureId = TextureId::User(212);
    let ctx = Context::default();
    let mut colors = crate::Colors::fixed(false);
    colors.background = Color32::WHITE;
    colors.surface = Color32::BLACK;
    colors.surface_container = Color32::GREEN;
    colors.apply(&ctx);
    let frame = |panel, scene, fallback| {
        let mut sheet = GlassBottomSheet::new("band");
        if panel {
            sheet = sheet.backdrop_texture(PANEL);
        }
        if scene {
            sheet = sheet.progressive_texture(BAND);
        }
        if let Some(color) = fallback {
            sheet = sheet.container_color(color);
        }
        let out = ctx.run(raw(vec![]), |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    let (_, panel) = ui.allocate_space(vec2(200., 200.));
                    let header = Rect::from_min_size(panel.min, vec2(200., 80.));
                    let slots = std::array::from_fn(|_| ui.painter().add(Shape::Noop));
                    sheet.paint.paint_band(ui, header, 0., 1., slots);
                });
        });
        let mut meshes = out.shapes.iter().filter_map(|s| match &s.shape {
            Shape::Mesh(mesh) => Some(mesh),
            _ => None,
        });
        if panel && scene {
            assert_eq!(meshes.next().unwrap().texture_id, BAND);
        }
        let gradient = meshes.next().unwrap();
        assert_eq!(gradient.texture_id, TextureId::default());
        assert!(meshes.next().is_none());
        assert_eq!(
            gradient.vertices.last().unwrap().color,
            Color32::TRANSPARENT
        );
        (gradient.vertices.len(), gradient.vertices[0].color)
    };
    for fallback in [None, Some(Color32::RED)] {
        assert_eq!(
            frame(true, true, fallback),
            (12, Color32::GREEN.gamma_multiply(0.36))
        );
        for (panel, scene) in [(true, false), (false, true), (false, false)] {
            assert_eq!(
                frame(panel, scene, fallback),
                (8, fallback.unwrap_or(Color32::BLACK))
            );
        }
    }
}

#[test]
fn full_width_sheet_covers_the_last_pixel_centers_at_triple_density() {
    const PANEL: TextureId = TextureId::User(313);
    const BAND: TextureId = TextureId::User(314);
    const DENSITY: f32 = 3.;
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut open = true;
    // GlassBottomSheetSurfaceTest uses 1220x900. Repeat with a fractional
    // bottom in logical points so both trailing edges need the correction.
    for (height, layered) in [(900., false), (899., false), (899., true)] {
        let pixels = vec2(1220., height);
        let mut frame = || {
            let mut input = raw(vec![]);
            input.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, pixels / DENSITY));
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(DENSITY);
            ctx.run(input, |ctx| {
                GlassBottomSheet::new("full width")
                    .backdrop_texture(PANEL)
                    .stroke(None)
                    .sample_scrim(layered)
                    .progressive_blur(layered)
                    .progressive_texture(BAND)
                    .scroll_offset(1.)
                    .show(ctx, &mut open, |ui| ui.add_space(200.));
            })
        };
        let _ = frame();
        let out = frame();
        let jobs = ctx.tessellate(out.shapes, out.pixels_per_point);
        let capture = |id| {
            let (clip, mesh) = jobs
                .iter()
                .find_map(|entry| match &entry.primitive {
                    Primitive::Mesh(mesh) if mesh.texture_id == id => Some((entry.clip_rect, mesh)),
                    _ => None,
                })
                .expect("sheet backdrop");
            for v in &mesh.vertices {
                let pos = v.pos * DENSITY;
                let sample = v.uv.to_vec2() * pixels;
                assert!(
                    (sample - pos.to_vec2()).length() < 0.001,
                    "{id:?} {sample:.5?} {pos:.5?}"
                );
            }
            (clip, mesh)
        };
        if layered {
            capture(BAND);
        }
        let (clip, mesh) = capture(PANEL);
        // The transparent outside vertices also extend beyond the last
        // pixel on a short fill. Check the opaque contour separately.
        let path: Vec<_> = mesh
            .vertices
            .iter()
            .filter(|v| v.color == Color32::WHITE)
            .map(|v| v.pos * DENSITY)
            .collect();
        let opaque = crate::material::clip::PreparedClip::new(&path);
        let check = |x: f32, y: f32| {
            let center = pos2(x + 0.5, y + 0.5);
            assert!(clip.contains(center / DENSITY));
            assert!(opaque.contains(center - Vec2::splat(0.001)), "{center:?}");

            // Sample the actual triangles. A vertex may be outside the
            // viewport, but a fragment center must see its own screen texel.
            let (texel, alpha) = mesh
                .triangles()
                .find_map(|indices| {
                    let tri = indices.map(|index| &mesh.vertices[index as usize]);
                    let [a, b, c] = tri.map(|v| v.pos * DENSITY - center);
                    let cross = |u: Vec2, v: Vec2| u.dot(v.rot90());
                    let weights = [cross(b, c), cross(c, a), cross(a, b)];
                    let area = weights.iter().sum::<f32>();
                    if area == 0. || weights.iter().any(|w| w * area < 0.) {
                        return None;
                    }
                    let mut uv = Vec2::ZERO;
                    let mut alpha = 0.;
                    for (v, w) in tri.into_iter().zip(weights) {
                        uv += v.uv.to_vec2() * (w / area);
                        alpha += f32::from(v.color.a()) * (w / area);
                    }
                    Some((uv * pixels, alpha))
                })
                .expect("pixel center in a sheet triangle");
            assert!(
                (texel - center.to_vec2()).length() < 0.001,
                "{center:?} {texel:?}"
            );
            alpha
        };
        let mid = (mesh.calc_bounds().center().y * DENSITY).floor();
        let interior = check(1200., mid);
        assert!((interior - 255.).abs() < 0.001);
        // On a solid white scene the interpolated coverage is also the
        // premultiplied channel value. Match the upstream 4/255 tolerance.
        for x in 1214..1220 {
            assert!((check(x as f32, mid) - interior).abs() <= 4.);
        }
        assert!((check(610., height - 1.) - interior).abs() <= 4.);
        assert!((check(1219., height - 1.) - interior).abs() <= 4.);
    }
}

#[test]
fn transformed_sheet_samples_the_unrounded_screen_origin() {
    use egui::emath::TSTransform;
    const PANEL: TextureId = TextureId::User(315);
    let ctx = Context::default();
    let mut input = raw(vec![]);
    let screen = Rect::from_min_size(pos2(1. / 3., 2. / 3.), vec2(1220., 899.) / 3.);
    input.screen_rect = Some(screen);
    input
        .viewports
        .get_mut(&egui::ViewportId::ROOT)
        .unwrap()
        .native_pixels_per_point = Some(3.);
    let out = ctx.run(input, |ctx| {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                ctx.set_transform_layer(ui.layer_id(), TSTransform::new(vec2(13., 7.), 1.25));
                GlassBottomSheetSurface::new()
                    .backdrop_texture(PANEL)
                    .stroke(None)
                    .paint(ui, Rect::from_min_size(pos2(20., 20.), vec2(200., 120.)));
            });
    });
    let mesh = out
        .shapes
        .iter()
        .find_map(|entry| match &entry.shape {
            egui::Shape::Mesh(mesh) if mesh.texture_id == PANEL => Some(mesh),
            _ => None,
        })
        .expect("transformed sheet backdrop");
    for vertex in &mesh.vertices {
        let projected = screen.min + vertex.uv.to_vec2() * screen.size();
        assert!(projected.distance(vertex.pos) * out.pixels_per_point < 0.001);
    }
}

#[test]
fn prepared_surface_skips_invisible_panels_and_clips_only_the_lighting() {
    use egui::Shape;
    const PANEL: TextureId = TextureId::User(311);
    let ctx = Context::default();
    let rect = Rect::from_min_size(pos2(20., 20.), vec2(220., 120.));
    let out = ctx.run(raw(vec![]), |ctx| {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let surface = GlassBottomSheetSurface::new().backdrop_texture(PANEL);
                let before = ctx.graphics_mut(|g| g.entry(ui.layer_id()).next_idx());
                surface.paint(ui, rect.translate(vec2(0., 600.)));
                let after = ctx.graphics_mut(|g| g.entry(ui.layer_id()).next_idx());
                assert_eq!(before.0, after.0);
                let slot = ui.painter().add(Shape::Noop);
                surface.decorate(
                    ui,
                    SheetPaint {
                        slot,
                        rect,
                        radius: 24.,
                        scrim: Color32::TRANSPARENT,
                    },
                );
            });
    });
    let mut captures = 0;
    let mut lights = 0;
    for entry in out.shapes {
        if entry.clip_rect == rect {
            assert!(matches!(&entry.shape, Shape::Mesh(m) if m.texture_id != PANEL));
            lights += 1;
        }
        if let Shape::Mesh(mesh) = entry.shape
            && mesh.texture_id == PANEL
        {
            captures += 1;
            assert!((mesh.calc_bounds().bottom() - rect.bottom()).abs() < 1.);
        }
    }
    assert_eq!((captures, lights), (1, 1));
}

#[test]
fn upward_pull_extends_one_glass_capture_and_side_stroke_to_the_keyboard() {
    use egui::Shape;
    const PANEL: TextureId = TextureId::User(312);
    for overlay in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut open = true;
        let stroke = EdgeStroke::middle(false);
        let mut frame = |events| {
            let mut input = raw(events);
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(2.);
            let mut body = Rect::NOTHING;
            let out = ctx.run(input, |ctx| {
                body = GlassBottomSheet::new("upward-pull")
                    .progressive_blur(overlay)
                    .window_insets(0., 100.)
                    .backdrop_texture(PANEL)
                    .stroke(stroke)
                    .show(ctx, &mut open, |ui| ui.add_space(160.))
                    .rect
                    .unwrap();
            });
            (body, out)
        };
        let _ = frame(vec![]);
        let (rest, _) = frame(vec![]);
        assert_eq!(rest.bottom(), 500.);
        let start = rest.center_top() + vec2(0., 12.);
        let _ = frame(vec![Event::PointerMoved(start), button(start, true)]);
        let (held, out) = frame(vec![Event::PointerMoved(start - vec2(0., 160.))]);
        assert!(held.bottom() < rest.bottom());
        assert_eq!(held.height(), rest.height());
        let surface = held.union(rest);
        let mut captures = 0;
        let mut lights = 0;
        for entry in out.shapes {
            let Shape::Mesh(mesh) = entry.shape else {
                continue;
            };
            let bottom = mesh.calc_bounds().bottom();
            if mesh.texture_id == PANEL {
                captures += 1;
                assert!((bottom - surface.bottom()).abs() < 1.);
            } else if entry.clip_rect == surface {
                lights += 1;
                // The bottom stroke is hidden past the clip by its width,
                // bevel and one pixel, plus the mesh's half-pixel AA fringe.
                let extra = stroke.width + stroke.bevel + 1.5 / out.pixels_per_point;
                assert!((bottom - surface.bottom() - extra).abs() < 0.01);
            }
        }
        assert_eq!((captures, lights), (1, 1), "overlay={overlay}");
    }
}

#[test]
fn fallback_surface_is_opaque_and_keeps_the_panel_clip() {
    let ctx = Context::default();
    let rect = Rect::from_min_size(pos2(20., 20.), vec2(200., 130.));
    let out = ctx.run(raw(vec![]), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            let slot = ui.painter().add(egui::Shape::Noop);
            let clip = ui.clip_rect();
            GlassBottomSheetSurface::new()
                .container_color(Color32::from_black_alpha(77))
                .decorate(
                    ui,
                    SheetPaint {
                        slot,
                        rect,
                        radius: 24.,
                        scrim: Color32::from_black_alpha(51),
                    },
                );
            assert_eq!(ui.clip_rect(), clip);
        });
    });
    let meshes = ctx.tessellate(out.shapes, out.pixels_per_point);
    assert!(meshes.iter().any(|job| {
        match &job.primitive {
            Primitive::Mesh(mesh) => mesh
                .vertices
                .iter()
                .any(|v| v.color == Color32::BLACK && v.pos.y > 149. && v.pos.y < 151.),
            _ => false,
        }
    }));
    assert!(meshes.iter().any(|job| job.clip_rect == rect));
}
