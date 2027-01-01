// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{CentralPanel, Event, FullOutput, Modifiers, PointerButton, Pos2, RawInput, ViewportId};

fn frame(
    ctx: &Context,
    width: f32,
    density: f32,
    events: Vec<Event>,
    mut body: impl FnMut(&mut Ui),
) -> FullOutput {
    let mut raw = RawInput {
        screen_rect: Some(Rect::from_min_size(
            Pos2::ZERO,
            vec2(width, 1563.) / density,
        )),
        events,
        ..Default::default()
    };
    raw.viewports
        .get_mut(&ViewportId::ROOT)
        .unwrap()
        .native_pixels_per_point = Some(density);
    ctx.run(raw, |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            body(ui);
        });
    })
}

#[test]
fn separate_preview_margins_weights_and_aspect_ratios_use_pixel_constraints() {
    let ctx = Context::default();
    for (width, density, wide) in [
        (720., 1.75, false),
        (473., 1.25, false),
        (909., 1.5, true),
        (440., 2., true),
    ] {
        let px = |v: f32| (v * density).round();
        frame(&ctx, width, density, vec![], |ui| {
            let previews = preview_row(ui, wide);
            let [a, b] = previews.each_ref().map(|p| p.response.rect);
            let gap = px(4.);
            let room = width - 2. * px(12.) - gap;
            assert_eq!(px(a.width()), (room / 2.).floor());
            assert_eq!(px(b.width()), (room / 2.).ceil());
            assert_eq!(px(a.left()), px(12.));
            assert_eq!(px(b.right()), width - px(12.));
            assert_eq!(px(b.left() - a.right()), gap);
            for p in previews {
                let card = p.response.rect;
                assert_eq!(px(card.top()), px(8.));
                assert_eq!(px(p.border.top()), px(8.) + px(6.));
                assert_eq!(px(p.image.top()), px(8.) + 2. * px(6.));
                assert_eq!(px(p.image.width()), px(card.width()) - 2. * px(6.));
                assert_eq!(
                    px(p.image.height()),
                    (px(p.image.width()) / if wide { 2. } else { 1. }).round()
                );
                assert_eq!(px(p.label_top.y - p.border.bottom()), px(8.));
                assert_eq!(
                    px(card.bottom() - p.label_top.y),
                    px(6.)
                        + p.label.rows.len() as f32
                            * px(TextStyles::default().body2.line_height_points())
                );
            }
            assert_eq!(px(ui.cursor().top() - a.bottom().max(b.bottom())), px(12.));
        });
    }
}

#[test]
fn both_inner_margins_are_clickable_and_selection_updates_in_the_release_frame() {
    let ctx = Context::default();
    ctx.tessellation_options_mut(|o| o.feathering = false);
    let (width, density) = (720., 1.75);
    let mut hits = [Rect::NOTHING; 2];
    frame(&ctx, width, density, vec![], |ui| {
        hits = preview_row(ui, false).map(|p| p.response.rect)
    });
    let mut settings = Settings::new(false);
    settings.sub = 1;
    let mut run = |events| {
        let mut ink = C::TRANSPARENT;
        let out = frame(&ctx, width, density, events, |ui| {
            ink = Palette::of(ui).primary;
            settings.show(ui);
        });
        (settings.dark, settings.follow_system, out, ink)
    };
    run(vec![]);
    for (idx, pos) in [
        (1, hits[1].center_top() + vec2(0., 1.)),
        (0, hits[0].center_bottom() - vec2(0., 1.)),
    ] {
        for pressed in [true, false] {
            let (dark, system, out, ink) = run(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    pressed,
                    button: PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                },
            ]);
            if !pressed {
                assert_eq!(dark, idx == 1);
                assert!(!system);
                let selected: Vec<_> = out
                    .shapes
                    .iter()
                    .filter_map(|s| {
                        let Shape::Mesh(mesh) = &s.shape else {
                            return None;
                        };
                        (mesh.texture_id == egui::TextureId::default()
                            && hits
                                .iter()
                                .any(|hit| (mesh.calc_bounds().width() - hit.width()).abs() < 0.01)
                            && mesh.vertices.iter().all(|v| v.color == ink))
                        .then_some(mesh)
                    })
                    .collect();
                assert_eq!(selected.len(), 1);
                let bounds = selected[0].calc_bounds();
                assert!((bounds.center().x - hits[idx].center().x).abs() < 0.01);
                assert!((bounds.width() - hits[idx].width()).abs() < 0.01);
                // The 3dp stroke lies inside the original 26dp contour.
                let tangent = bounds.left_top() + vec2(26. * DEFAULT_EXTENSION, 0.);
                let vertices = &selected[0].vertices;
                assert!(vertices.iter().any(|v| v.pos.distance(tangent) < 0.01));
                let inner = &vertices[vertices.len() / 2..];
                let inner_top = inner.iter().map(|v| v.pos.y).reduce(f32::min).unwrap();
                assert!((inner_top - bounds.top() - 3.).abs() < 0.01);
            }
        }
    }
}

#[test]
fn preference_trailing_slot_reserves_its_spacer_before_the_sixty_percent_cap() {
    let ctx = Context::default();
    for density in [1.2, 1.5, 1.75, 2.] {
        frame(&ctx, 509., density, vec![], |ui| {
            let (row, trailing) = setting_row(ui, "Label", 56.5, |ui| ui.max_rect());
            let px = |points: f32| (points * density).round() as i32;
            assert_eq!(px(row.rect.right() - trailing.right()), px(16.));
            let room = px(row.rect.width()) - 2 * px(16.) - px(8.);
            assert_eq!(px(trailing.width()), room * 6 / 10);
        });
    }
}

#[test]
fn settings_group_insets_match_rounded_physical_margins() {
    let ctx = Context::default();
    for scale in [1.2, 1.5, 1.75, 2.] {
        for squircle in [true, false] {
            frame(&ctx, 720., scale, vec![], |ui| {
                ui.add_space(dp(ui, 12.));
                let mut width = 0.;
                let mut top = 0.;
                group(ui, squircle, |ui| {
                    top = ui.cursor().top();
                    width = ui.available_width();
                    ui.allocate_space(vec2(width, 40.));
                });
                let inset = (12. * scale).round();
                assert_eq!((width * scale).round(), 720. - 2. * inset);
                assert_eq!((top * scale).round(), inset);
                assert_eq!(((ui.cursor().top() - top - 40.) * scale).round(), inset);
            });
        }
    }
}

fn platform_context() -> Context {
    use miuix::typography::{FontWeight, set_platform_metrics};

    let ctx = Context::default();
    let mut fonts = egui::FontDefinitions::default();
    let family = fonts.families[&egui::FontFamily::Proportional].clone();
    for weight in [FontWeight::Normal, FontWeight::Medium, FontWeight::Bold] {
        fonts.families.insert(weight.family(), family.clone());
    }
    ctx.set_fonts(fonts);
    set_platform_metrics(&ctx, true);
    ctx
}

#[test]
fn preview_edges_fade_over_one_pixel_without_doubling_translucent_fills() {
    let ctx = Context::default();
    for density in [1., 1.25, 1.75, 2.] {
        let fill = C::from_white_alpha(89);
        let rect = Rect::from_min_size(egui::pos2(22., 40.), vec2(121., 6.));
        let output = frame(&ctx, 720., density, vec![], |ui| {
            gradient(ui.painter(), rect, 3., DEFAULT_EXTENSION, fill, fill);
            gradient(
                ui.painter(),
                Rect::NOTHING,
                3.,
                DEFAULT_EXTENSION,
                fill,
                fill,
            );
        });
        let mesh = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Mesh(mesh) => Some(mesh),
                _ => None,
            })
            .unwrap();
        assert!(mesh.is_valid());
        assert_eq!(mesh.vertices[0].pos, rect.center());
        assert!(
            mesh.vertices
                .iter()
                .all(|v| v.color == fill || v.color == C::TRANSPARENT)
        );
        for pair in mesh.vertices[1..].as_chunks::<2>().0 {
            assert_eq!(pair[0].color, fill);
            assert_eq!(pair[1].color, C::TRANSPARENT);
            assert!((pair[0].pos.distance(pair[1].pos) * density - 1.).abs() < 0.001);
        }
        for tri in mesh.indices.as_chunks::<3>().0 {
            let [a, b, c] = [tri[0], tri[1], tri[2]].map(|i| mesh.vertices[i as usize].pos);
            assert!((b - a).rot90().dot(c - a) <= 0.);
        }
    }
}

#[test]
fn preview_gradient_maps_each_row_to_the_same_color_and_reuses_both_stops() {
    let ctx = Context::default();
    let stops = [rgb(0x406eff), rgb(0x55b9fa)];
    let mut previous = None;
    for (density, wide) in [(1.75, false), (1.25, true)] {
        let mut images = [Rect::NOTHING; 2];
        let out = frame(&ctx, 720., density, vec![], |ui| {
            images = preview_row(ui, wide).map(|p| p.image);
            for rect in images {
                gradient(
                    ui.painter(),
                    rect,
                    20.,
                    DEFAULT_EXTENSION,
                    stops[0],
                    stops[1],
                );
            }
        });
        let meshes: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|entry| match &entry.shape {
                Shape::Mesh(mesh) if mesh.texture_id != egui::TextureId::default() => Some(mesh),
                _ => None,
            })
            .collect();
        assert_eq!(meshes.len(), 2);
        let id = meshes[0].texture_id;
        for (mesh, rect) in meshes.into_iter().zip(images) {
            assert!(mesh.is_valid());
            assert_eq!(mesh.texture_id, id);
            for v in &mesh.vertices {
                let row = (v.pos.y - rect.top()) / rect.height();
                assert_eq!(v.uv.x, 0.5);
                assert!((2. * v.uv.y - 0.5 - row).abs() < 1e-6);
                assert!(v.color == C::WHITE || v.color == C::TRANSPARENT);
            }
        }
        let mut uploads = out.textures_delta.set.iter().filter(|(key, _)| *key == id);
        if let Some(last) = previous {
            assert_eq!(id, last);
        } else {
            let (_, delta) = uploads.next().expect("gradient texture");
            assert_eq!(delta.options, egui::TextureOptions::LINEAR);
            let egui::ImageData::Color(image) = &delta.image;
            assert_eq!(image.size, [1, 2]);
            assert_eq!(image.pixels, stops);
        }
        assert!(uploads.next().is_none());
        previous = Some(id);
    }
}

#[test]
fn platform_previews_use_the_medium_face_and_measure_every_wrapped_line() {
    let ctx = platform_context();
    for (width, density, wide) in [(720., 1.75, false), (178., 1.5, false), (943., 1.25, true)] {
        let mut wrapped = false;
        frame(&ctx, width, density, vec![], |ui| {
            let previews = preview_row(ui, wide);
            let style = TextStyles::default().body2.medium();
            let height = style.line_height_for(ui);
            let font = style.font_id(ui);
            let mut bottom = 0_f32;
            for preview in previews {
                let rows = preview.label.rows.len();
                wrapped |= rows > 1;
                let format = &preview.label.job.sections[0].format;
                assert_eq!(format.font_id, font);
                assert_eq!(format.extra_letter_spacing, 0.);
                assert_eq!(format.line_height, Some(height));
                let end = preview.label_top.y + height * rows as f32 + dp(ui, 6.);
                assert!((preview.response.rect.bottom() - end).abs() < 0.01);
                bottom = bottom.max(end);
            }
            assert_eq!(
                ((ui.cursor().top() - bottom) * density).round(),
                (12. * density).round()
            );
        });
        if width < 200. {
            assert!(wrapped);
        }
    }
}

#[test]
fn scoped_theme_labels_override_only_the_attributes_used_by_settings() {
    use miuix::typography::{FontWeight, MeshLabels, set_platform_metrics};

    let styles = TextStyles {
        body2: TextStyle::new(20.).bold().line_height(1.5),
        main: TextStyle::new(17.).bold().line_height(1.25),
        ..Default::default()
    };
    for platform in [false, true] {
        let ctx = platform_context();
        set_platform_metrics(&ctx, platform);
        let mut settings = Settings::new(false);
        let (out, labels) = MeshLabels::capture(|| {
            frame(&ctx, 720., 1., vec![], |ui| {
                styles.scope(ui, |ui| {
                    for preview in preview_row(ui, true) {
                        let format = &preview.label.job.sections[0].format;
                        assert_eq!(format.font_id.size, 20.);
                        if platform {
                            assert_eq!(format.font_id.family, FontWeight::Medium.family());
                        }
                        assert_eq!(format.line_height, Some(30.));
                        assert_eq!(preview.response.rect.bottom() - preview.label_top.y, 36.);
                    }
                    settings.scale_preference(ui);
                });
            })
        });
        let value = out
            .shapes
            .iter()
            .filter_map(|entry| match &entry.shape {
                Shape::Text(t) => Some(t.galley.as_ref()),
                Shape::Mesh(mesh) => labels.get(mesh),
                _ => None,
            })
            .find(|g| g.text() == "100%")
            .expect("scale value");
        let format = &value.job.sections[0].format;
        assert_eq!(format.font_id, FontId::new(20., FontWeight::Bold.family()));
        assert_eq!(format.line_height, Some(25.));
    }
}

#[test]
fn platform_settings_use_the_switch_height_and_the_component_minimum() {
    for density in [1., 1.25, 1.75, 2.] {
        let ctx = platform_context();
        let mut observed = [0.; 3];
        let mut expected = [0.; 3];
        let px = |v: f32| (v * density).round();
        frame(&ctx, 720., density, vec![], |ui| {
            let mut checked = false;
            let mut index = 0;
            let start = ui.cursor().top();
            toggle(ui, "Show FPS Monitor", &mut checked);
            let next = ui.cursor().top();
            let arrow = arrow(ui, "Theme Settings", "", None);
            let menu = dropdown(ui, "Style", &mut index, &["Original", "Glass"]);
            let title = px(TextStyle::new(17.).medium().line_height_for(ui));
            let row = |slot: f32| px(56.).max(2. * px(16.) + title.max(px(slot)));
            expected = [row(28.), row(16.), row(16.)];
            observed = [
                px(next - start),
                px(arrow.rect.height()),
                px(menu.rect.height()),
            ];
        });
        assert_eq!(observed, expected, "density={density}");
    }
}

#[test]
fn global_scale_slider_and_dialog_handle_their_own_clicks() {
    for native in [false, true] {
        for on_slider in [true, false] {
            let ctx = if native {
                platform_context()
            } else {
                Context::default()
            };
            let mut settings = Settings::new(false);
            let mut draw = |events| {
                let mut target = Pos2::ZERO;
                frame(&ctx, 720., 1.75, events, |ui| {
                    settings.scale_preference(ui);
                    let y = if on_slider {
                        ui.cursor().top() - dp(ui, 16.) - dp(ui, 28.) * 0.5
                    } else {
                        dp(ui, 16.) + 8.
                    };
                    target = egui::pos2(ui.max_rect().center().x, y);
                });
                target
            };
            let pos = draw(vec![]);
            for pressed in [true, false] {
                draw(vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ]);
            }
            assert_eq!(settings.scale_input.is_some(), !on_slider);
            assert_eq!(settings.applied_scale, if on_slider { 95. } else { 100. });
        }
    }
}

#[test]
fn global_scale_requests_one_tick_at_an_interior_key_point() {
    let ctx = Context::default();
    let mut settings = Settings::new(false);
    let mut draw = |events| {
        frame(&ctx, 420., 1., events, |ui| {
            settings.scale_preference(ui);
        })
    };
    let output = draw(vec![]);
    let track = output
        .shapes
        .iter()
        .filter_map(|item| {
            let Shape::Path(path) = &item.shape else {
                return None;
            };
            let rect = Rect::from_points(&path.points);
            ((rect.height() - 28.).abs() < 0.01).then_some(rect)
        })
        .max_by(|a, b| a.width().total_cmp(&b.width()))
        .unwrap();
    let pos = track.left_center() + vec2(14. + (track.width() - 28.) / 3., 0.);
    for pressed in [true, false] {
        draw(vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: Modifiers::NONE,
            },
        ]);
    }
    assert_eq!(settings.applied_scale, 90.);
    let requests = miuix::take_haptic_events(&ctx);
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].kind, miuix::HapticFeedbackType::TextHandleMove);
}

#[test]
fn changing_visible_preferences_keeps_the_next_row_stable_and_clickable() {
    exercise_setting_changes(Context::default());
    exercise_setting_changes(platform_context());
}

fn exercise_setting_changes(ctx: Context) {
    let mut settings = Settings::new(false);
    let mut render = |events| {
        let output = frame(&ctx, 720., 1.75, events, |ui| {
            settings.show(ui);
        });
        let label = |text| {
            output.shapes.iter().find_map(|item| match &item.shape {
                Shape::Text(shape) if shape.galley.text() == text => {
                    Some(shape.visual_bounding_rect().center())
                }
                _ => None,
            })
        };
        (
            label("Show TopAppBar"),
            label("TopAppBar Style"),
            label("Show NavigationBar"),
            label("Theme Settings"),
            settings.sub,
        )
    };
    let start = render(vec![]);
    let mut click = |pos| {
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        render(vec![Event::PointerMoved(pos), button(true)]);
        render(vec![button(false)]);
        render(vec![])
    };
    let hidden = click(start.0.unwrap());
    assert!(
        start.1.is_some() && hidden.1.is_none(),
        "{start:?} → {hidden:?}"
    );
    assert!(hidden.2.unwrap().y < start.2.unwrap().y);
    let restored = click(hidden.0.unwrap());
    assert_eq!(start, restored);
    let theme = click(restored.3.unwrap());
    assert_eq!(theme.4, 1);
}

fn floating_toggle_layout(
    ctx: &Context,
    settings: &mut Settings,
) -> (Pos2, Option<(egui::Id, Rect)>) {
    // After end_pass, read_response can refer to the previous widget map.
    // Observe the focus rectangle and the painted label from the same layout.
    let mut focused = None;
    let output = frame(ctx, 720., 1., vec![], |ui| {
        settings.main_page(ui);
        focused = ctx
            .memory(|m| m.focused())
            .and_then(|id| ctx.read_response(id).map(|r| (id, r.rect)));
    });
    let center = output
        .shapes
        .iter()
        .find_map(|item| match &item.shape {
            Shape::Text(text) if text.galley.text() == "Use FloatingNavigationBar" => {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
        .expect("compact navigation toggle");
    (center, focused)
}

#[test]
fn changing_the_floating_bar_mode_retains_keyboard_focus() {
    use egui::Key;
    for ctx in [platform_context(), Context::default()] {
        let mut settings = Settings::new(false);
        let (pos, _) = floating_toggle_layout(&ctx, &mut settings);
        let key = |key| {
            let events = [true, false].map(|pressed| Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            });
            events.to_vec()
        };
        let focused = (0..32)
            .find_map(|_| {
                frame(&ctx, 720., 1., key(Key::Tab), |ui| settings.main_page(ui));
                let id = ctx.memory(|m| m.focused())?;
                ctx.read_response(id)?.rect.contains(pos).then_some(id)
            })
            .expect("Tab reaches the floating navigation row");
        for expected in [false, true] {
            frame(&ctx, 720., 1., key(Key::Space), |ui| settings.main_page(ui));
            let (pos, current) = floating_toggle_layout(&ctx, &mut settings);
            assert_eq!(settings.floating, expected);
            assert!(!settings.badges);
            assert_eq!(ctx.memory(|m| m.focused()), Some(focused));
            let (id, rect) = current.expect("focus row was drawn");
            assert_eq!(id, focused);
            assert!(rect.contains(pos), "focused {rect:?}, label {pos:?}");
        }
    }
}

#[test]
fn widening_during_a_floating_toggle_press_does_not_change_badges() {
    let ctx = platform_context();
    let mut settings = Settings::new(false);
    let (pos, _) = floating_toggle_layout(&ctx, &mut settings);
    let button = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    frame(
        &ctx,
        720.,
        1.,
        vec![Event::PointerMoved(pos), button(true)],
        |ui| settings.main_page(ui),
    );
    settings.wide = true;
    frame(&ctx, 1080., 1., vec![], |ui| settings.main_page(ui));
    frame(&ctx, 1080., 1., vec![button(false)], |ui| {
        settings.main_page(ui)
    });
    assert!(settings.floating);
    assert!(!settings.badges);
}

#[test]
fn navigation_items_fade_and_clip_from_the_bottom_at_physical_pixel_boundaries() {
    let ctx = platform_context();
    let density = 1.75;
    let sample = |visible| {
        let mut measured = None;
        let mut extent = 0.;
        frame(&ctx, 720., density, vec![], |ui| {
            let top = ui.cursor().top();
            navigation_item(ui, "item", visible, |child| {
                let row = child.allocate_exact_size(vec2(200., 60.), Sense::hover()).0;
                measured = Some((row, child.clip_rect(), child.opacity()));
            });
            extent = ui.cursor().top() - top;
        });
        (extent, measured)
    };
    let (full, _) = sample(true);
    assert_eq!(full, 60.);
    assert_eq!(sample(false).0, full);
    sample(false);
    let (visible, item) = sample(false);
    let (row, clip, alpha) = item.unwrap();
    assert!(alpha > 0. && alpha < 1.);
    let pixels = |pt: f32| (pt * density).round();
    assert_eq!(pixels(visible), pixels(full * alpha));
    assert_eq!(pixels(clip.top()), 0.);
    assert_eq!(pixels(clip.bottom()), pixels(visible));
    assert_eq!(pixels(row.bottom()), pixels(visible));
    assert!(row.top() < clip.top());
    ctx.style_mut(|s| s.animation_time = 0.);
    assert_eq!(sample(false), (0., None));
    assert_eq!(sample(true).0, full);
}

#[test]
fn monet_rows_reveal_the_key_color_then_the_palette_and_spec_without_jumping() {
    let ctx = platform_context();
    let mut settings = Settings::new(false);
    let render = |settings: &mut Settings| {
        let out = frame(&ctx, 720., 1.75, vec![], |ui| {
            settings.theme(ui);
        });
        out.shapes
            .iter()
            .find_map(|item| match &item.shape {
                Shape::Text(text) if text.galley.text() == "Appearance & Interaction" => {
                    Some(text.visual_bounding_rect().center().y)
                }
                _ => None,
            })
            .expect("first heading below the dynamic color group")
    };
    let closed = render(&mut settings);
    settings.monet = true;
    assert_eq!(render(&mut settings), closed);
    let entering = render(&mut settings);
    ctx.style_mut(|s| s.animation_time = 0.);
    let key_only = render(&mut settings);
    assert!(closed < entering && entering < key_only);

    settings.seed = 1;
    let full = render(&mut settings);
    assert!(key_only < full);
    ctx.style_mut(|s| s.animation_time = 0.3);
    settings.seed = 0;
    assert_eq!(render(&mut settings), full);
    let exiting = render(&mut settings);
    assert!(key_only < exiting && exiting < full);
    ctx.style_mut(|s| s.animation_time = 0.);
    assert_eq!(render(&mut settings), key_only);
    settings.monet = false;
    assert_eq!(render(&mut settings), closed);
}

#[test]
fn navigation_visibility_keeps_following_rows_in_place_until_the_exit_starts() {
    let ctx = platform_context();
    let mut settings = Settings::new(false);
    let render = |settings: &mut Settings| {
        let out = frame(&ctx, 840., 1.75, vec![], |ui| settings.main_page(ui));
        out.shapes
            .iter()
            .find_map(|item| match &item.shape {
                Shape::Text(text) if text.galley.text() == "Show FloatingToolbar" => {
                    Some(text.visual_bounding_rect().center().y)
                }
                _ => None,
            })
            .expect("persistent toolbar setting")
    };
    let initial = render(&mut settings);
    settings.nav = false;
    assert_eq!(render(&mut settings), initial);
    let moving = render(&mut settings);
    ctx.style_mut(|s| s.animation_time = 0.);
    let collapsed = render(&mut settings);
    assert!(collapsed < moving && moving < initial);
    settings.nav = true;
    assert_eq!(render(&mut settings), initial);
}
