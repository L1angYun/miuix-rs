// SPDX-License-Identifier: GPL-3.0-only
// Integration checks for the shared BasicComponent, Card and Button defaults.
use super::*;
use crate::{GlassSurface, Icon, text::Text};
use egui::{
    CentralPanel, Context, Event, Frame, FullOutput, PointerButton, Pos2, RawInput, Vec2,
    ViewportId,
};

fn render<T>(
    ctx: &Context,
    width: f32,
    time: f64,
    events: Vec<Event>,
    mut draw: impl FnMut(&mut Ui) -> T,
) -> (T, FullOutput) {
    let mut result = None;
    let output = ctx.run(
        RawInput {
            time: Some(time),
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 900.))),
            events,
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                result = Some(draw(ui));
            });
        },
    );
    (result.unwrap(), output)
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

fn click(pos: Pos2) -> Vec<Event> {
    vec![
        Event::PointerMoved(pos),
        button(pos, true),
        button(pos, false),
    ]
}

fn label<'a>(output: &'a FullOutput, text: &str) -> &'a egui::epaint::TextShape {
    output
        .shapes
        .iter()
        .find_map(|entry| match &entry.shape {
            Shape::Text(t) if t.galley.text() == text => Some(t),
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing {text:?}"))
}

#[test]
fn compact_rows_mirror_actions_and_remeasure_wrapped_headings_and_summaries() {
    for rtl in [false, true] {
        let ctx = Context::default();
        let title = "A longer preference title";
        let summary = "First\nSecond";
        let draw = |ui: &mut Ui| {
            let align = if rtl { Align::Max } else { Align::Min };
            ui.with_layout(Layout::top_down(align), |ui| {
                let mut start = Rect::NOTHING;
                let row = Preference::new(title)
                    .summary(summary)
                    .start_action(|ui| {
                        start = ui.allocate_exact_size(vec2(24., 24.), Sense::click()).0;
                    })
                    .show(ui, |ui| {
                        ui.allocate_exact_size(vec2(32., 26.), Sense::click()).0
                    });
                let next = Preference::new("Next").show(ui, |_| ()).response.rect;
                (row.response.rect, start, row.inner, next)
            })
            .inner
        };
        for (time, width) in [(0., 260.), (0.1, 260.), (0.2, 560.), (0.3, 560.)] {
            let ((row, start, end, next), output) = render(&ctx, width, time, vec![], draw);
            let heading = &label(&output, title).galley;
            let body = &label(&output, summary).galley;
            assert_eq!(body.rows.len(), 2);
            assert_eq!(heading.rows.len() > 1, width == 260.);
            assert_eq!(
                heading.job.halign,
                if rtl { Align::Max } else { Align::Min }
            );
            assert_eq!(start.left(), if rtl { width - 40. } else { 16. });
            assert_eq!(end.left(), if rtl { 16. } else { width - 48. });
            assert_eq!(row.height(), 32. + heading.rows.len() as f32 * 24. + 40.);
            assert_eq!(next.top(), row.bottom());
            assert_eq!(next.height(), 56.);
            assert_eq!(start.center().y, row.center().y);
            assert_eq!(end.center().y, row.center().y);
            if matches!(time, 0.1 | 0.3) {
                assert_eq!(output.platform_output.num_completed_passes, 1);
            }
        }
    }
}

#[test]
fn cards_and_surfaces_clip_an_opaque_child_to_the_actual_contour() {
    for scale in [1., 1.75] {
        for kind in 0..3 {
            let ctx = Context::default();
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(120., 100.))),
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(scale);
            let mut bounds = Rect::NOTHING;
            let output = ctx.run(input, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let content = |ui: &mut Ui| {
                        let rect = ui.allocate_space(vec2(ui.available_width(), 80.)).1;
                        ui.painter().rect_filled(rect, 0., Color32::RED);
                        ui.painter().text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            "Inside",
                            FontId::proportional(13.),
                            Color32::BLUE,
                        );
                    };
                    bounds = if kind == 0 {
                        Surface::new().corner_radius(16.).show(ui, content)
                    } else {
                        Card::new().show_indication(kind == 2).show(ui, content)
                    }
                    .response
                    .rect;
                });
            });
            assert_eq!(label(&output, "Inside").galley.rows.len(), 1);
            let jobs = ctx.tessellate(output.shapes, output.pixels_per_point);
            let covered = |p| {
                jobs.iter().any(|job| {
                    let egui::epaint::Primitive::Mesh(m) = &job.primitive else {
                        return false;
                    };
                    job.clip_rect.contains(p)
                        && m.indices.as_chunks::<3>().0.iter().any(|indices| {
                            let [a, b, c] = [0, 1, 2].map(|i| m.vertices[indices[i] as usize]);
                            if [a, b, c].iter().any(|v| v.color != Color32::RED) {
                                return false;
                            }
                            let side = |a: Pos2, b: Pos2| (p - a).dot((b - a).rot90());
                            let d = [side(a.pos, b.pos), side(b.pos, c.pos), side(c.pos, a.pos)];
                            d.iter().all(|&x| x >= 0.) || d.iter().all(|&x| x <= 0.)
                        })
                })
            };
            assert!(covered(bounds.center() + vec2(0., 14.)));
            for corner in [
                bounds.left_top(),
                bounds.right_top(),
                bounds.left_bottom(),
                bounds.right_bottom(),
            ] {
                assert!(
                    !covered(corner.lerp(bounds.center(), 0.025)),
                    "kind {kind} at {scale}x"
                );
            }
        }
    }
}

#[test]
fn text_and_icon_use_the_same_scoped_content_color_in_nested_surfaces() {
    let ctx = Context::default();
    let check = |ui: &mut Ui, color| {
        let layout = Text::new("Content").layout(ui, Vec2::INFINITY);
        assert_eq!(layout.galley.job.sections[0].format.color, color);
        let mut painted = None;
        ui.add(Icon::from_painter(None, |_, _, tint| painted = tint));
        assert_eq!(painted, Some(color));
    };
    for custom in [false, true] {
        let mut colors = Colors::fixed(true);
        if custom {
            colors.on_background = Color32::YELLOW;
            colors.on_surface = Color32::RED;
            colors.on_surface_container = colors.on_surface;
        }
        colors.apply(&ctx);
        render(&ctx, 460., 0., vec![], |ui| {
            check(ui, colors.on_background);
            Surface::new().show(ui, |ui| {
                check(ui, colors.on_surface);
                Surface::new()
                    .content_color(Color32::BLUE)
                    .show(ui, |ui| check(ui, Color32::BLUE));
                check(ui, colors.on_surface);
            });
            Card::new()
                .padding(16)
                .show(ui, |ui| check(ui, colors.on_surface_container));
            GlassSurface::new()
                .content_color(colors.on_surface)
                .show(ui, |ui| check(ui, colors.on_surface));
            check(ui, colors.on_background);
            ui.visuals_mut().override_text_color = Some(Color32::GREEN);
            check(ui, Color32::GREEN);
        });
    }
}

#[test]
fn text_buttons_wrap_without_reducing_the_legacy_single_line_hit_bounds() {
    let ctx = Context::default();
    let draw = |ui: &mut Ui| {
        let normal = ui.add(Button::new("Save").width(140.));
        let narrow = ui.add(Button::new("Save changes").width(100.));
        let multi = ui.add(Button::new("Cancel\nchanges").width(160.));
        (normal, narrow, multi)
    };
    let ((normal, narrow, multi), output) = render(&ctx, 320., 0., vec![], draw);
    assert_eq!(normal.rect.height(), 46.5);
    for (r, value) in [(&narrow, "Save changes"), (&multi, "Cancel\nchanges")] {
        let text = &label(&output, value).galley;
        assert!(!text.elided && text.rows.len() >= 2);
        assert!(r.rect.height() >= 65.);
    }
    let p = narrow.rect.center_bottom() - vec2(0., 14.);
    let ((normal, narrow, multi), _) = render(&ctx, 320., 0.1, click(p), draw);
    assert!(narrow.clicked() && !normal.clicked() && !multi.clicked());
}

#[test]
fn card_overrides_are_local_and_the_insets_stay_inside_the_hit_target() {
    let colors = Colors::fixed(false);
    let fill = Color32::from_black_alpha(64);
    for clickable in [false, true] {
        let ctx = Context::default();
        colors.apply(&ctx);
        let draw = |time, events| {
            render(&ctx, 320., time, events, |ui| {
                let body = |ui: &mut Ui| {
                    let text = Text::new("Body").layout(ui, Vec2::INFINITY);
                    let ink = text.galley.job.sections[0].format.color;
                    let rect = ui.allocate_space(vec2(ui.available_width(), 44.)).1;
                    (rect, ink)
                };
                let margin = Margin {
                    left: 13,
                    right: 19,
                    top: 7,
                    bottom: -2,
                };
                let custom = Card::new()
                    .padding(4)
                    .inside_margin(margin)
                    .corner_radius(9.)
                    .squircle_enabled(false)
                    .color(fill)
                    .content_color(Color32::BLUE)
                    .clickable(clickable)
                    .long_press(clickable)
                    .show(ui, body);
                let sibling = Card::new().inside_margin(margin).padding(3).show(ui, body);
                assert_eq!(crate::text::content_color(ui), colors.on_background);
                (custom, sibling)
            })
        };
        let ((custom, sibling), output) = draw(0., vec![]);
        let a = custom.response.rect;
        let b = sibling.response.rect;
        assert_eq!(a.size(), vec2(320., 51.));
        assert_eq!(
            custom.inner,
            (
                Rect::from_min_max(a.min + vec2(13., 7.), a.max - vec2(19., 0.)),
                Color32::BLUE
            )
        );
        assert_eq!(sibling.inner, (b.shrink(3.), colors.on_surface_container));
        let mut paths = output.shapes.iter().filter_map(|entry| {
            let shape = match &entry.shape {
                Shape::Vec(layers) => layers.first()?,
                shape => shape,
            };
            match shape {
                Shape::Path(path) => Some((path.fill, path.points.clone())),
                _ => None,
            }
        });
        assert_eq!(
            paths.next(),
            Some((fill, Squircle::new(false).points(a, 9.)))
        );
        assert_eq!(
            paths.next(),
            Some((colors.surface_container, Squircle::default().points(b, 16.)))
        );
        let in_margin = a.left_center() + vec2(5., 0.);
        let ((custom, sibling), _) = draw(0.1, click(in_margin));
        assert_eq!(custom.response.clicked(), clickable);
        assert!(!sibling.response.clicked());
    }
}

#[test]
fn card_clicks_are_independent_of_feedback_and_child_activation() {
    for feedback in [
        PressFeedbackType::None,
        PressFeedbackType::Sink,
        PressFeedbackType::Tilt,
    ] {
        for indication in [false, true] {
            let ctx = Context::default();
            let draw = |time: f64, events: Vec<Event>, enabled: bool| {
                render(&ctx, 360., time, events, |ui| {
                    if !enabled {
                        ui.disable();
                    }
                    Card::new()
                        .clickable(true)
                        .show_indication(indication)
                        .press_feedback(feedback)
                        .padding(16)
                        .show(ui, |ui| {
                            let inner = ui.add(Button::new("Inside"));
                            ui.label("Tap card");
                            inner
                        })
                })
                .0
            };
            let card = draw(0., vec![], true);
            let p = card.response.rect.center();
            assert!(!card.inner.rect.contains(p));
            let sub = draw(0.1, click(card.inner.rect.center()), true);
            assert!(sub.inner.clicked() && !sub.response.clicked());
            let body = draw(0.2, click(p), true);
            assert!(body.response.clicked() && !body.inner.clicked());
            body.response.request_focus();
            let key = Event::Key {
                key: Key::Enter,
                pressed: true,
                physical_key: None,
                repeat: false,
                modifiers: Modifiers::NONE,
            };
            assert!(draw(0.3, vec![key], true).response.clicked());
            assert!(!draw(0.4, click(p), false).response.clicked());
        }
    }
}

#[test]
fn passive_cards_keep_external_feedback_without_owning_focus_or_clicks() {
    for glass in [false, true] {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let draw = |time: f64, events: Vec<Event>, held: bool, enabled: bool| {
            let (hit, output) = render(&ctx, 160., time, events, |ui| {
                if !enabled {
                    ui.disable();
                }
                let child = |ui: &mut Ui| {
                    let (_, rect) = ui.allocate_space(vec2(160., 64.));
                    ui.painter().circle_filled(rect.center(), 10., Color32::RED);
                };
                if glass {
                    crate::GlassCard::new()
                        .press_feedback(PressFeedbackType::Sink)
                        .clickable(false)
                        .hold_down(held)
                        .show(ui, child)
                        .response
                } else {
                    Card::new()
                        .clickable(false)
                        .press_feedback(PressFeedbackType::Sink)
                        .hold_down(held)
                        .show(ui, child)
                        .response
                }
            });
            assert!(!hit.sense.senses_click() && !hit.sense.is_focusable());
            assert!(!hit.clicked() && !hit.has_focus());
            let radius = output
                .shapes
                .iter()
                .find_map(|item| match &item.shape {
                    Shape::Circle(circle) => Some(circle.radius),
                    _ => None,
                })
                .unwrap();
            let expected = if held && enabled { 9.4 } else { 10. };
            assert!((radius - expected).abs() < 1e-5);
            hit
        };
        let first = draw(0., vec![], true, true);
        first.request_focus();
        let p = first.rect.center();
        assert_eq!(draw(0.1, click(p), true, true).rect, first.rect);
        draw(0.2, vec![], true, false);
        draw(0.3, vec![], true, true);
        draw(0.4, vec![], false, true);
    }
}

#[test]
fn short_only_cards_reject_cancelled_releases_key_repeats_and_native_holds() {
    for glass in [false, true] {
        let ctx = Context::default();
        ctx.options_mut(|o| o.input_options.max_click_duration = 0.5);
        let draw = |time: f64, events: Vec<Event>, enabled: bool| {
            render(&ctx, 260., time, events, |ui| {
                if !enabled {
                    ui.disable();
                }
                let child = |ui: &mut Ui| ui.set_min_height(64.);
                if glass {
                    crate::GlassCard::new()
                        .clickable(true)
                        .long_press(false)
                        .show(ui, child)
                        .response
                } else {
                    Card::new()
                        .clickable(true)
                        .long_press(false)
                        .show(ui, child)
                        .response
                }
            })
            .0
        };
        let first = draw(0., vec![], true);
        first.request_focus();
        let key = |repeat| Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat,
            modifiers: Modifiers::NONE,
        };
        assert!(draw(0.01, vec![key(false)], true).clicked());
        assert!(!draw(0.02, vec![key(true)], true).clicked());
        let p = first.rect.center();
        let down = || vec![Event::PointerMoved(p), button(p, true)];
        let touch = |phase| Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(1),
            phase,
            pos: p,
            force: None,
        };
        draw(0.1, down(), true);
        assert!(!draw(0.11, vec![], false).enabled());
        assert!(!draw(0.12, vec![button(p, false)], true).clicked());
        let mut start = down();
        start.push(touch(egui::TouchPhase::Start));
        draw(0.2, start.clone(), true);
        draw(0.21, vec![touch(egui::TouchPhase::Cancel)], true);
        assert!(!draw(0.22, vec![button(p, false)], true).clicked());
        assert!(draw(0.3, click(p), true).clicked());
        draw(0.4, start, true);
        assert!(!draw(1., vec![], true).long_touched());
        let up = draw(
            1.1,
            vec![button(p, false), touch(egui::TouchPhase::End)],
            true,
        );
        assert!(!up.clicked() && !up.long_touched());
    }
}

#[test]
fn a_long_press_can_be_the_only_action_and_never_repeats_or_fires_on_release() {
    for short in [false, true] {
        let ctx = Context::default();
        ctx.options_mut(|opts| opts.input_options.max_click_duration = 0.45);
        let draw = |time, events| {
            render(&ctx, 300., time, events, |ui| {
                let mut card = Card::new().long_press(true);
                if short {
                    card = card.clickable(true);
                }
                card.show(ui, |ui| ui.allocate_space(vec2(120., 80.)))
                    .response
            })
            .0
        };
        let p = draw(0., vec![]).rect.center();
        let down = || vec![Event::PointerMoved(p), button(p, true)];
        assert_eq!(draw(0.05, click(p)).clicked(), short);
        assert!(!draw(0.1, down()).long_touched());
        assert!(!draw(0.4, vec![]).long_touched());
        let held = draw(0.6, vec![]);
        assert!(held.long_touched() && !held.clicked());
        assert!(!draw(0.7, vec![]).long_touched());
        let release = draw(0.8, vec![button(p, false)]);
        assert!(!release.clicked() && !release.long_touched());
        draw(1., down());
        draw(1.1, vec![Event::PointerMoved(p + vec2(60., 0.))]);
        assert!(!draw(1.6, vec![Event::PointerMoved(p)]).long_touched());
        assert!(!draw(1.7, vec![button(p, false)]).clicked());
        draw(2., down());
        draw(2.1, vec![Event::WindowFocused(false)]);
        assert!(!draw(2.2, vec![button(p, false)]).clicked());
    }
}

#[test]
fn card_holds_measure_motion_only_between_the_primary_down_and_up() {
    for glass in [false, true] {
        let ctx = Context::default();
        ctx.options_mut(|opts| {
            opts.input_options.max_click_duration = 0.5;
            opts.input_options.max_click_dist = 8.;
        });
        let draw = |time, events| {
            render(&ctx, 300., time, events, |ui| {
                let child = |ui: &mut Ui| ui.set_min_height(72.);
                if glass {
                    crate::GlassCard::new().long_press(true).show(ui, child)
                } else {
                    Card::new().long_press(true).show(ui, child)
                }
                .response
            })
            .0
        };
        let p = draw(0., vec![]).rect.center();
        let hover = || Event::PointerMoved(p + vec2(40., 0.));
        let down = || vec![Event::PointerMoved(p), button(p, true)];
        draw(0.1, vec![hover(), Event::PointerMoved(p), button(p, true)]);
        assert!(draw(0.7, vec![]).long_touched());
        assert!(!draw(0.8, vec![button(p, false)]).long_touched());

        // The host first draws past the timeout in the release frame.
        draw(0.9, down());
        let up = draw(1.5, vec![button(p, false), hover()]);
        assert!(up.long_touched() && !up.clicked());

        // egui retains interact_pos for the frame that loses the pointer.
        draw(1.7, down());
        assert!(!draw(2.3, vec![Event::PointerGone]).long_touched());
        assert!(!draw(2.4, vec![button(p, false)]).long_touched());

        // A move on the down frame must not shift the slop origin.
        draw(
            2.5,
            vec![button(p, true), Event::PointerMoved(p + vec2(5., 0.))],
        );
        assert!(!draw(3.1, vec![Event::PointerMoved(p + vec2(9., 0.))]).long_touched());
        assert!(!draw(3.2, vec![button(p, false)]).long_touched());
    }
}

#[test]
fn a_batched_repress_transfers_one_long_press_to_the_front_card() {
    for glass in [false, true] {
        for retry in [false, true] {
            let ctx = Context::default();
            ctx.options_mut(|o| {
                o.input_options.max_click_duration = 0.5;
                o.input_options.max_click_dist = 64.;
            });
            let draw = |time, events, discard| {
                render(&ctx, 300., time, events, |ui| {
                    let mut card = |index, x| {
                        let bounds = Rect::from_min_size(egui::pos2(x, 0.), vec2(180., 72.));
                        let mut child =
                            ui.new_child(egui::UiBuilder::new().id_salt(index).max_rect(bounds));
                        let content = |ui: &mut Ui| ui.set_min_height(72.);
                        if glass {
                            crate::GlassCard::new()
                                .long_press(true)
                                .show(&mut child, content)
                        } else {
                            Card::new().long_press(true).show(&mut child, content)
                        }
                        .response
                    };
                    let hits = [card(0, 0.), card(1, 90.)];
                    if discard && ui.ctx().current_pass_index() == 0 {
                        ui.ctx().request_discard("Repeat overlapping card layout");
                    }
                    hits.map(|hit| hit.long_touched())
                })
                .0
            };
            let a = egui::pos2(60., 36.);
            let b = egui::pos2(110., 36.);
            let none = [false, false];
            assert_eq!(draw(0., vec![], false), none);
            assert_eq!(draw(0.1, vec![button(a, true)], false), none);
            assert_eq!(
                draw(0.3, vec![button(a, false), button(b, true)], retry),
                none
            );
            assert_eq!(draw(0.35, vec![], false), none);
            assert_eq!(draw(0.61, vec![], false), none);
            assert_eq!(draw(0.81, vec![], false), [false, true]);
            assert_eq!(draw(0.85, vec![], false), none);
            assert_eq!(draw(0.9, vec![button(b, false)], false), none);
        }
    }
}

#[test]
fn custom_button_row_remeasures_both_axes_and_inherits_the_primary_color() {
    for rtl in [false, true] {
        let ctx = Context::default();
        Palette::LIGHT.apply(&ctx);
        let draw = |time, events, height| {
            render(&ctx, 360., time, events, |ui| {
                ui.with_layout(
                    Layout::top_down(if rtl { Align::Max } else { Align::Min }),
                    |ui| {
                        Button::new("Open").primary().show(ui, |ui| {
                            assert_eq!(crate::text::content_color(ui), Palette::LIGHT.on_primary);
                            let icon = ui.allocate_exact_size(vec2(24., height), Sense::hover()).0;
                            let label = ui.allocate_exact_size(vec2(64., 14.), Sense::hover()).0;
                            (icon, label)
                        })
                    },
                )
                .inner
            })
        };
        let (first, _) = draw(0., vec![], 34.);
        assert_eq!(first.response.rect.size(), vec2(120., 60.));
        for (time, height) in [(0.1, 34.), (0.2, 24.), (0.3, 24.)] {
            let (row, out) = draw(time, vec![], height);
            let (icon, caption) = row.inner;
            let rect = row.response.rect;
            assert_eq!(rect.height(), height + 26.);
            assert_eq!(icon.center().y, rect.center().y);
            assert_eq!(caption.center().y, rect.center().y);
            assert_eq!(icon.union(caption).center().x, rect.center().x);
            assert_eq!(icon.left() > caption.left(), rtl);
            if matches!(time, 0.1 | 0.3) {
                assert_eq!(out.platform_output.num_completed_passes, 1);
            }
        }
        let hit = draw(0.4, click(first.response.rect.center()), 24.).0;
        assert!(hit.response.clicked());
    }
}

#[test]
fn custom_button_is_large_enough_for_a_real_icon_and_miuix_text() {
    let ctx = Context::default();
    let (button, output) = render(&ctx, 380., 0., vec![], |ui| {
        Button::new("Add").primary().width(200.).show(ui, |ui| {
            let icon = ui.add(Icon::new(crate::Symbol::Search));
            let text = ui.add(Text::new("Find"));
            (icon.rect, text.rect)
        })
    });
    let (icon, text) = button.inner;
    assert_eq!(icon.height(), 24.);
    assert!(text.height() >= 17.);
    assert!((icon.center().y - text.center().y).abs() < 0.5);
    assert!((icon.union(text).center().x - button.response.rect.center().x).abs() < 0.5);
    assert_eq!(label(&output, "Find").galley.rows.len(), 1);
}

#[test]
fn desktop_button_wrap_uses_platform_lines_and_single_line_is_opt_in() {
    let ctx = Context::default();
    let mut fonts = egui::FontDefinitions::default();
    let stack = fonts.families[&egui::FontFamily::Proportional].clone();
    fonts
        .families
        .insert(crate::typography::FontWeight::Normal.family(), stack);
    ctx.set_fonts(fonts);
    crate::typography::set_platform_metrics(&ctx, true);
    let ((a, b, line), out) = render(&ctx, 320., 0., vec![], |ui| {
        assert!(crate::typography::uses_platform_metrics(ui));
        let a = ui.add(Button::new("Save changes").width(112.));
        let b = ui.add_enabled(
            false,
            Button::new("Cancel changes").width(112.).single_line(true),
        );
        (a, b, TextStyle::new(17.).line_height_for(ui))
    });
    let long = &label(&out, "Save changes").galley;
    assert!(!long.elided && long.rows.len() >= 2);
    assert!(a.rect.height() >= line * 2. + 26. - 0.02);
    assert!(!b.enabled());
    assert!((b.rect.height() - (line + 26.)).abs() < 0.02);
    assert_eq!(label(&out, "Cancel changes").galley.rows.len(), 1);
}
