// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{
    CentralPanel, Context, Event, Frame, FullOutput, ImeEvent, Key, Modifiers, PointerButton, Pos2,
    RawInput, Sense,
    text::{CCursor, CCursorRange},
};

fn frame(ctx: &Context, events: Vec<Event>, mut content: impl FnMut(&mut Ui)) -> FullOutput {
    ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(360., 540.))),
            events,
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default()
                .frame(Frame::NONE)
                .show(ctx, |ui| content(ui));
        },
    )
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

fn painted(output: &FullOutput, value: &str) -> Option<Pos2> {
    output.shapes.iter().find_map(|shape| match &shape.shape {
        Shape::Text(text) if text.galley.text() == value => Some(text.pos),
        _ => None,
    })
}

#[test]
fn desktop_caret_tracks_the_row_without_expanding_the_painted_line() {
    const INK: Color32 = Color32::from_rgb(31, 62, 99);
    for scale in [1., 1.75, 2.5] {
        let ctx = crate::typography::test_metrics_context(true);
        ctx.set_pixels_per_point(scale);
        ctx.style_mut(|s| s.visuals.text_cursor.blink = false);
        let id = Id::new("desktop-caret");
        let mut value = String::new();
        let mut draw = |events| {
            let mut layout = None;
            let output = frame(&ctx, events, |ui| {
                ui.add(
                    GlassTextField::new(&mut value)
                        .id(id)
                        .label("Name")
                        .cursor_color(INK)
                        .on_text_layout(|l| layout = Some(l)),
                );
            });
            let line = output.shapes.iter().find_map(|s| match &s.shape {
                Shape::LineSegment { points, stroke } if stroke.color == INK => {
                    Some((*points, stroke.width))
                }
                _ => None,
            });
            let layout = layout.unwrap();
            assert_eq!(
                layout.cursor_rect,
                output.platform_output.ime.map(|ime| ime.cursor_rect)
            );
            (layout, line)
        };
        assert!(draw(vec![]).1.is_none());
        ctx.memory_mut(|m| m.request_focus(id));
        for events in [
            vec![],
            vec![Event::Text("Mi".into())],
            vec![],
            vec![key(Key::Backspace)],
        ] {
            let (layout, line) = draw(events);
            let ([top, bottom], width) = line.unwrap();
            let row = layout
                .galley
                .pos_from_cursor(layout.cursor_range.unwrap().primary)
                .translate(layout.galley_pos.to_vec2());
            assert!((width * scale - scale.floor().max(1.)).abs() < 0.001);
            assert!((top.x - width * 0.5 - row.left()).abs() < 0.001);
            assert!((top.y - row.top()).abs() < 0.001);
            assert!((bottom.y - row.bottom()).abs() < 0.001);
        }
        let mut state = TextEdit::load_state(&ctx, id).unwrap();
        state
            .cursor
            .set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(1))));
        TextEdit::store_state(&ctx, id, state);
        assert!(draw(vec![]).1.is_none());
    }
}

#[test]
fn clipped_decorations_leave_the_editor_and_its_layout_intact() {
    let ctx = Context::default();
    let id = Id::new("clipped-field");
    let mut value = String::new();
    let mut draw = |clipped: bool, events| {
        let mut bounds = Rect::NOTHING;
        let output = frame(&ctx, events, |ui| {
            if clipped {
                ui.shrink_clip_rect(Rect::from_min_max(pos2(0., 120.), pos2(360., 540.)));
            }
            bounds = ui
                .add(
                    GlassTextField::new(&mut value)
                        .id(id)
                        .label("Weight")
                        .suffix("kg")
                        .single_line(true)
                        .backdrop_texture(TextureId::User(73)),
                )
                .rect;
        });
        (bounds, output)
    };
    let (original, shown) = draw(false, vec![]);
    assert!(painted(&shown, "Weight").is_some() && painted(&shown, "kg").is_some());
    ctx.memory_mut(|m| m.request_focus(id));
    let (clipped, hidden) = draw(true, vec![Event::Text("2".into())]);
    assert_eq!(original, clipped);
    assert!(painted(&hidden, "Weight").is_none() && painted(&hidden, "kg").is_none());
    assert!(ctx.memory(|m| m.has_focus(id)));
    assert_eq!(value, "2");
}

#[test]
fn desktop_label_hint_and_plain_editor_use_the_same_shaped_stops() {
    // The bundled stack gives Normal and Medium the same face. A fallback
    // at the start must not shift the baseline of the Latin suffix.
    for scale in [1., 1.75] {
        let ctx = crate::typography::test_metrics_context(true);
        ctx.set_pixels_per_point(scale);
        for text in ["mmmmmmmmmm", "😀米A"] {
            let draw = |label: bool, mut value: String| {
                let output = frame(&ctx, vec![], |ui| {
                    let field = GlassTextField::new(&mut value).width(240.);
                    ui.add(if label {
                        field.label(text)
                    } else {
                        field.hint(text).single_line(true)
                    });
                });
                let run = output
                    .shapes
                    .iter()
                    .find_map(|entry| match &entry.shape {
                        Shape::Text(t) if t.galley.text() == text => Some(t),
                        _ => None,
                    })
                    .unwrap();
                let row = &run.galley.rows[0];
                let stops: Vec<_> = row.glyphs.iter().map(|g| g.pos.x).collect();
                let baseline = run.pos.y + row.pos.y + row.glyphs.last().unwrap().pos.y;
                (
                    stops,
                    baseline,
                    run.galley.job.sections[0].format.line_height,
                )
            };
            let title = draw(true, String::new());
            let hint = draw(false, String::new());
            let typed = draw(false, text.to_owned());
            assert_eq!(title.2, hint.2);
            assert_eq!(title.0, hint.0);
            assert_eq!(typed.0, hint.0);
            assert!((typed.1 - hint.1).abs() * scale <= 0.51);
            assert!((title.1 - hint.1).abs() * scale <= 0.51);
        }
    }
}

#[cfg(windows)]
#[test]
fn desktop_misans_plain_value_uses_the_label_atlas_without_replacing_selection() {
    let Ok(bytes) = std::fs::read("C:/Windows/Fonts/MiSans-Medium.ttf") else {
        return;
    };
    let ctx = crate::typography::test_metrics_context(true);
    let mut fonts = egui::FontDefinitions::default();
    fonts
        .font_data
        .insert("MiSans".into(), egui::FontData::from_owned(bytes).into());
    fonts.families.insert(
        crate::typography::FontWeight::Normal.family(),
        vec!["MiSans".into()],
    );
    ctx.set_fonts(fonts);
    ctx.set_pixels_per_point(1.75);
    let id = Id::new("mixed");
    let mut value = "Mi米17".to_owned();
    let mut draw = |selection: CCursorRange| {
        let mut state = TextEditState::default();
        state.cursor.set_char_range(Some(selection));
        let mut caret = None;
        let out = frame(&ctx, vec![], |ui| {
            ui.memory_mut(|m| m.request_focus(id));
            ui.add(
                GlassTextField::new(&mut value)
                    .id(id)
                    .single_line(true)
                    .state(&mut state)
                    .on_text_layout(|l| caret = l.cursor_rect),
            );
        });
        assert_eq!(caret, Some(out.platform_output.ime.unwrap().cursor_rect));
        out
    };
    let plain = draw(CCursorRange::one(CCursor::new(5)));
    assert!(plain.shapes.iter().any(|entry| matches!(&entry.shape,
        Shape::Mesh(mesh) if mesh.texture_id != TextureId::default())));
    let selected = draw(CCursorRange::two(CCursor::new(1), CCursor::new(3)));
    assert!(selected.shapes.iter().any(|entry| matches!(&entry.shape,
        Shape::Text(t) if t.galley.text() == "Mi米17")));
}

#[test]
fn desktop_multiline_hint_uses_the_label_line_height_and_starts_at_the_top() {
    let ctx = crate::typography::test_metrics_context(true);
    let draw = |hint: &str, rows| {
        let mut value = String::new();
        let mut line_height = 0.;
        let output = frame(&ctx, vec![], |ui| {
            line_height = TextStyle::new(FONT).medium().line_height_for(ui);
            ui.add(GlassTextField::new(&mut value).min_lines(rows).hint(hint));
        });
        let text = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                Shape::Text(t) if t.galley.text() == hint => Some(t),
                _ => None,
            })
            .unwrap();
        let job = &text.galley.job;
        assert_eq!(job.sections[0].format.line_height, Some(line_height));
        assert!(job.wrap.max_width.is_finite());
        (text.pos, text.galley.rows.len())
    };
    let (start, rows) = draw("Text field", 1);
    assert_eq!(rows, 1);
    assert_eq!(draw("Text field\nSecond line", 4), (start, 2));
}

#[test]
fn desktop_hint_disappears_on_the_input_frame_and_returns_on_deletion() {
    check_desktop_hint_editing(true);
    check_desktop_hint_editing(false);
}

fn check_desktop_hint_editing(single: bool) {
    let ctx = crate::typography::test_metrics_context(true);
    let id = Id::new("desktop-hint");
    let mut value = String::new();
    let mut draw = |events| {
        frame(&ctx, events, |ui| {
            ui.add(
                GlassTextField::new(&mut value)
                    .single_line(single)
                    .id(id)
                    .font(FontId::proportional(40.))
                    .hint("Hint"),
            );
        })
    };
    assert!(painted(&draw(vec![]), "Hint").is_some());
    ctx.memory_mut(|m| m.request_focus(id));
    let typed = draw(vec![Event::Text("a".into())]);
    assert!(painted(&typed, "Hint").is_none());
    assert!(painted(&typed, "a").is_some());
    let hint = |out: &FullOutput| {
        let mut found = out.shapes.iter().filter_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == "Hint" => Some((t.pos, s.clip_rect)),
            _ => None,
        });
        let geometry = found.next().unwrap();
        assert!(found.next().is_none(), "duplicate hint");
        geometry
    };
    let deleted = draw(vec![key(Key::Backspace)]);
    let idle = draw(vec![]);
    assert_eq!(hint(&deleted), hint(&idle));
    assert!(ctx.memory(|m| m.has_focus(id)));
    assert_eq!(
        deleted.platform_output.ime.unwrap().cursor_rect,
        idle.platform_output.ime.unwrap().cursor_rect
    );
    assert!(deleted.platform_output.events.iter().any(|e| {
        let info = e.widget_info();
        info.current_text_value.as_deref() == Some("") && info.hint_text.as_deref() == Some("Hint")
    }));
}

#[test]
fn colors_follow_linear_background_luminance_even_when_disabled() {
    let ctx = Context::default();
    let mut c = Colors::fixed(false);
    c.background = Color32::from_gray(160);
    c.on_background = Color32::WHITE;
    let (base, label) = defaults(&c);
    assert_eq!((base.a(), label.a()), (26, 128));
    c.background = Color32::from_gray(210);
    assert_eq!((defaults(&c).0.a(), defaults(&c).1.a()), (24, 115));
    let output = frame(&ctx, vec![], |ui| {
        ui.add(
            GlassTextField::new(&mut String::new())
                .enabled(false)
                .label("Title")
                .label_color(label),
        );
    });
    assert!(
        output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, Shape::Text(t)
        if t.galley.job.sections[0].format.color == label))
    );
}

#[test]
fn scoped_main_style_applies_to_the_value_while_explicit_font_takes_precedence() {
    let ctx = Context::default();
    let output = frame(&ctx, vec![], |ui| {
        let styles = TextStyles {
            main: TextStyle::new(24.),
            ..Default::default()
        };
        styles.scope(ui, |ui| {
            ui.add(GlassTextField::new(&mut "glass".to_owned()));
            ui.add(crate::TextField::new(&mut "regular".to_owned()));
            ui.add(crate::TextField::new(&mut "override".to_owned()).font(FontId::monospace(19.)));
        });
        ui.add(GlassTextField::new(&mut "default".to_owned()));
    });
    for (value, size) in [
        ("glass", 24.),
        ("regular", 24.),
        ("override", 19.),
        ("default", 17.),
    ] {
        assert!(output.shapes.iter().any(|s| matches!(&s.shape,
            Shape::Text(t) if t.galley.text() == value && t.galley.job.sections[0].format.font_id.size == size)));
    }
}

#[test]
fn read_only_preserves_focus_with_capacity_and_disabled_clears_focus() {
    let ctx = Context::default();
    let id = Id::new("edit");
    let mut value = String::from("Mi");
    let mut draw = |events, read_only, enabled| {
        let mut changed = false;
        frame(&ctx, events, |ui| {
            changed |= ui
                .add(
                    GlassTextField::new(&mut value)
                        .id(id)
                        .char_limit(4)
                        .read_only(read_only)
                        .enabled(enabled),
                )
                .changed();
        });
        (value.clone(), changed, ctx.memory(|m| m.has_focus(id)))
    };
    draw(vec![], true, true);
    ctx.memory_mut(|m| m.request_focus(id));
    let type_x = || vec![Event::Text("X".into())];
    assert_eq!(draw(type_x(), true, true), ("Mi".into(), false, true));
    assert_eq!(draw(type_x(), false, true), ("MiX".into(), true, true));
    assert_eq!(draw(type_x(), false, false), ("MiX".into(), false, false));
}

#[test]
fn glass_fill_texture_and_focus_ring_follow_the_scope_behind_edge_actions() {
    let texture = TextureId::User(38);
    let fill = Color32::from_white_alpha(27);
    let id = Id::new("scoped-field");
    for secure in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        ctx.set_pixels_per_point(1.75);
        let mut text = "123".to_owned();
        for smooth in [true, false, true] {
            let corners = Squircle::new(smooth);
            let mut rect = Rect::NOTHING;
            let output = frame(&ctx, vec![], |ui| {
                corners.scope(ui, |ui| {
                    ui.memory_mut(|m| m.request_focus(id));
                    let action = |ui: &mut Ui| {
                        let (area, _) = ui.allocate_exact_size(vec2(40., 32.), Sense::click());
                        ui.painter().rect_filled(area, 0., Color32::RED);
                    };
                    let field = if secure {
                        ui.add(
                            crate::GlassSecureTextField::new(&mut text)
                                .id(id)
                                .width(164.)
                                .backdrop_texture(texture)
                                .background_color(fill)
                                .trailing_content(action),
                        )
                    } else {
                        ui.add(
                            GlassTextField::new(&mut text)
                                .id(id)
                                .width(164.)
                                .backdrop_texture(texture)
                                .background_color(fill)
                                .trailing_content(action),
                        )
                    };
                    assert!(field.has_focus());
                    rect = field.rect;
                });
            });
            let path = corners.points(rect, GlassTextField::CORNER_RADIUS);
            let painter = ctx.layer_painter(egui::LayerId::background());
            let expected = crate::material::backdrop(&painter, &path, texture, 1.).unwrap();
            let mut order = Vec::new();
            for entry in &output.shapes {
                match &entry.shape {
                    Shape::Mesh(mesh) if mesh.texture_id == texture => {
                        assert_eq!(mesh.vertices, expected.vertices);
                        assert_eq!(mesh.indices, expected.indices);
                        order.push("texture");
                    }
                    Shape::Path(p) if p.fill == fill => {
                        assert_eq!(p.points, path);
                        order.push("tint");
                    }
                    Shape::Path(p) if p.stroke.width == 2. => {
                        if smooth {
                            assert_eq!(p.stroke.kind, egui::StrokeKind::Inside);
                            assert_eq!(p.points, path);
                        } else {
                            assert_eq!(p.stroke.kind, egui::StrokeKind::Middle);
                            assert_eq!(
                                p.points,
                                corners.points(rect.shrink(1.), GlassTextField::CORNER_RADIUS - 1.)
                            );
                        }
                        order.push("focus");
                    }
                    Shape::Rect(r) if r.fill == Color32::RED => {
                        assert_eq!(r.rect.right(), rect.right());
                        order.push("action");
                    }
                    _ => {}
                }
            }
            assert_eq!(order, ["texture", "tint", "focus", "action"]);
        }
    }
}

#[test]
fn empty_conditional_slots_still_replace_padding_on_their_logical_side() {
    for rtl in [false, true] {
        let ctx = Context::default();
        for leading in [false, true] {
            let _ = frame(&ctx, vec![], |ui| {
                let builder = UiBuilder::new().ui_stack_info(crate::menus::direction_info(rtl));
                ui.scope_builder(builder, |ui| {
                    let mut text = "7".to_owned();
                    let mut viewport = Rect::NOTHING;
                    let field = crate::GlassSecureTextField::new(&mut text)
                        .inside_margin(15, 16)
                        .on_text_layout(|layout| viewport = layout.text_clip_rect);
                    let rect = ui
                        .add(if leading {
                            field.leading_content(|_| {})
                        } else {
                            field.trailing_content(|_| {})
                        })
                        .rect;
                    let left = leading != rtl;
                    assert_eq!(viewport.left() - rect.left(), if left { 0. } else { 15. });
                    assert_eq!(rect.right() - viewport.right(), if left { 15. } else { 0. });
                });
            });
        }
    }
}

#[test]
fn actions_claim_only_measured_width_and_get_their_own_clicks() {
    let ctx = Context::default();
    let id = Id::new("action");
    let mut value = "X".to_owned();
    let mut draw = |events| {
        let mut clicked = false;
        let mut target = Rect::NOTHING;
        let output = frame(&ctx, events, |ui| {
            let response = ui.add(
                GlassTextField::new(&mut value)
                    .id(id)
                    .width(164.)
                    .leading_content(|ui| {
                        ui.allocate_exact_size(vec2(35., 20.), Sense::hover());
                    })
                    .trailing_content(|ui| {
                        let (r, action) = ui.allocate_exact_size(vec2(42., 28.), Sense::click());
                        target = r;
                        clicked |= action.clicked();
                    }),
            );
            assert_eq!(response.rect.right(), target.right());
            assert!((response.rect.center().y - target.center().y).abs() <= 0.5);
        });
        assert_eq!(painted(&output, "X").unwrap().x, 35.);
        (target.center(), clicked)
    };
    let (pos, _) = draw(vec![]);
    for pressed in [true, false] {
        let (_, clicked) = draw(vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            },
        ]);
        assert_eq!(clicked, !pressed);
    }
    assert!(!ctx.memory(|m| m.has_focus(id)));
}

#[test]
fn narrow_fields_retain_both_icons_then_keep_the_trailing_action() {
    let ctx = Context::default();
    let draw = |width| {
        let mut value = "X".to_owned();
        let output = frame(&ctx, vec![], |ui| {
            ui.add(
                GlassTextField::new(&mut value)
                    .width(width)
                    .leading_icon(Symbol::Search)
                    .trailing_icon(Symbol::Close),
            );
        });
        let pos = painted(&output, "X").unwrap();
        let mut found = [false; 2];
        for job in ctx.tessellate(output.shapes, output.pixels_per_point) {
            if let egui::epaint::Primitive::Mesh(m) = job.primitive {
                for v in &m.vertices {
                    if v.color.a() >= 100 && v.pos.y > 2. {
                        found[0] |= v.pos.x < 14.;
                        found[1] |= v.pos.x > width - 20.;
                    }
                }
            }
        }
        (pos.x, found)
    };
    assert_eq!(draw(95.), (24., [true, true]));
    assert_eq!(draw(72.), (24., [true, true]));
    assert_eq!(draw(68.), (16., [false, true]));
}

#[test]
fn typing_and_erasing_update_the_caret_and_label_in_the_same_frame() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let id = Id::new("name");
    let mut value = String::new();
    let mut draw = |events| {
        frame(&ctx, events, |ui| {
            ui.add(
                GlassTextField::new(&mut value)
                    .id(id)
                    .label("Name")
                    .single_line(true),
            );
        })
    };
    draw(vec![]);
    ctx.memory_mut(|m| m.request_focus(id));
    let before = draw(vec![]);
    let entered = draw(vec![Event::Text("M".into())]);
    let settled = draw(vec![]);
    assert_eq!(painted(&entered, "M"), painted(&settled, "M"));
    assert!(painted(&entered, "M").unwrap().y > painted(&before, "Name").unwrap().y);
    let anchor = |out: &FullOutput| out.platform_output.ime.as_ref().unwrap().cursor_rect.min.y;
    assert_eq!(anchor(&entered), anchor(&settled));
    let removed = draw(vec![key(Key::Backspace)]);
    assert_eq!(anchor(&removed), anchor(&before));
    assert_eq!(painted(&removed, "Name"), painted(&before, "Name"));
}

#[test]
fn scaled_floating_field_keeps_ime_viewport_and_caret_stable_after_commit() {
    let ctx = Context::default();
    let id = Id::new("scaled field");
    let mut text = String::new();
    let mut draw = |events| {
        frame(&ctx, events, |ui| {
            ctx.set_transform_layer(
                ui.layer_id(),
                egui::emath::TSTransform::new(vec2(7., 11.), 1.5),
            );
            ui.add(GlassTextField::new(&mut text).id(id).label("Name"));
        })
        .platform_output
        .ime
    };
    draw(vec![]);
    ctx.memory_mut(|m| m.request_focus(id));
    let before = draw(vec![]).unwrap();
    let entered = draw(vec![Event::Ime(ImeEvent::Commit("名".into()))]).unwrap();
    let settled = draw(vec![]).unwrap();
    assert_eq!(entered.rect, settled.rect);
    assert_eq!(entered.cursor_rect, settled.cursor_rect);
    assert_eq!(entered.cursor_rect.top() - before.cursor_rect.top(), 12.);
    let erased = draw(vec![key(Key::Backspace)]).unwrap();
    assert_eq!(erased.rect, before.rect);
    assert_eq!(erased.cursor_rect, before.cursor_rect);
}

#[test]
fn state_and_transformations_respect_selection_limits_and_password() {
    let ctx = Context::default();
    let id = Id::new("transformed");
    let mut value = "Mi".to_owned();
    let mut state = TextEditState::default();
    state
        .cursor
        .set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(2))));
    let mut draw = |events: Vec<Event>, password: bool| {
        let output = frame(&ctx, events, |ui| {
            ui.add(
                GlassTextField::new(&mut value)
                    .id(id)
                    .state(&mut state)
                    .input_transformation(|s| s.trim().to_uppercase())
                    .output_transformation(|_| {
                        assert!(!password);
                        '#'
                    })
                    .password(password)
                    .max_length_reject(3),
            );
        });
        (value.clone(), state.cursor.char_range().unwrap(), output)
    };
    draw(vec![], false);
    ctx.memory_mut(|m| m.request_focus(id));
    for rejected in ["    ", "long"] {
        let (value, range, _) = draw(vec![Event::Paste(rejected.into())], false);
        assert_eq!(value, "Mi");
        assert!(!range.is_empty());
    }
    let (value, range, out) = draw(vec![Event::Paste(" eg ".into())], false);
    assert_eq!(value, "EG");
    assert_eq!(range.primary.index, 2);
    assert!(painted(&out, "##").is_some());
    let (_, _, out) = draw(vec![], true);
    assert!(painted(&out, "EG").is_none() && painted(&out, "##").is_none());
}

#[test]
fn enter_submits_once_and_never_while_confirming_ime() {
    let ctx = Context::default();
    let id = Id::new("key");
    let mut value = String::new();
    let mut count = 0;
    let mut draw = |events| {
        frame(&ctx, events, |ui| {
            ui.add(
                GlassTextField::new(&mut value)
                    .id(id)
                    .on_keyboard_action(|| count += 1),
            );
        });
        (value.clone(), count)
    };
    draw(vec![]);
    ctx.memory_mut(|m| m.request_focus(id));
    draw(vec![
        Event::Ime(ImeEvent::Enabled),
        Event::Ime(ImeEvent::Preedit("mi".into())),
    ]);
    assert_eq!(
        draw(vec![
            Event::Ime(ImeEvent::Commit("米".into())),
            key(Key::Enter)
        ]),
        ("米".into(), 0)
    );
    let mut release = key(Key::Enter);
    if let Event::Key { pressed, .. } = &mut release {
        *pressed = false;
    }
    draw(vec![release]);
    assert_eq!(draw(vec![key(Key::Enter)]), ("米".into(), 1));
    assert!(ctx.memory(|m| m.has_focus(id)));
}

#[test]
fn multiline_uses_the_same_breaks_as_the_paragraph_even_before_a_fallback_line() {
    let ctx = crate::typography::test_metrics_context(true);
    let _ = frame(&ctx, vec![], |ui| {
        let style = TextStyle::new(17.);
        // Ubuntu Light's m has a fractional advance. Per-glyph rounding
        // loses a character at this width, unlike the shaped paragraph.
        let prefix = "mmmmmmmmmm";
        let width = style.single_line_width(ui, prefix).unwrap() + 1.;
        let mut value = format!("{prefix}\n😀A");
        let expected = style.layout_galley(ui, &value, Color32::WHITE, width);
        assert_eq!(expected.rows.len(), 2);
        let mut layout = None;
        let response = ui.add(
            GlassTextField::new(&mut value)
                .width(width)
                .inside_margin(0, 0)
                .text_style(style)
                .on_text_layout(|out| layout = Some(out)),
        );
        assert!(!response.changed());
        let actual = layout.unwrap();
        assert_eq!(actual.galley.text(), value);
        assert_eq!(actual.galley.rows.len(), expected.rows.len());
        for (row, reference) in actual.galley.rows.iter().zip(&expected.rows) {
            assert_eq!(row.text(), reference.text());
            assert_eq!(row.ends_with_newline, reference.ends_with_newline);
            for (g, r) in row.glyphs.iter().zip(&reference.glyphs) {
                assert_eq!(g.pos.x, r.pos.x);
            }
        }
        for i in 0..=value.chars().count() {
            assert_eq!(actual.original_to_display(i), i);
            assert_eq!(actual.display_to_original(i), i);
        }
    });
}

#[test]
fn limited_multiline_clamps_visible_rows_and_scrolls_without_growing() {
    let ctx = Context::default();
    let draw = |text: &str, mut offset: f32, single| {
        let mut size = Vec2::ZERO;
        let output = frame(&ctx, vec![], |ui| {
            let mut value = text.to_owned();
            let response = ui.add(
                GlassTextField::new(&mut value)
                    .min_lines(2)
                    .max_lines(2)
                    .scroll_offset(&mut offset)
                    .single_line(single),
            );
            size = response.rect.size();
        });
        (size, offset, painted(&output, text))
    };
    let (empty, _, _) = draw("", 0., false);
    let value = "one\ntwo\nthree\nfour";
    let (full, _, start) = draw(value, 0., false);
    let (scrolled, y, end) = draw(value, 15., false);
    assert_eq!(empty, full);
    assert_eq!(full, scrolled);
    assert_eq!(y, 15.);
    assert_eq!(start.unwrap().y - end.unwrap().y, 15.);
    assert!(draw(value, 0., true).0.y < empty.y);
}
