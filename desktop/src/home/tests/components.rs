// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
use super::*;

fn click_position(scene: &Scene, label: &str, lower: bool) -> Pos2 {
    let mut labels = scene.labels(label);
    labels.sort_by(|a, b| a.y.total_cmp(&b.y));
    assert_eq!(labels.len(), 2);
    labels[usize::from(lower)]
}

#[test]
fn button_columns_are_equal_and_the_rows_keep_a_twelve_point_gap() {
    let scene = Scene::section("Button");
    let cancel = scene.label("Cancel");
    let submit = scene.label("Submit");
    let disabled = scene.labels("Disabled");
    assert_eq!(disabled.len(), 2);
    for (at, below) in [cancel, submit].into_iter().zip(disabled) {
        assert!((below.x - at.x).abs() < 1.);
        assert!((below.y - at.y - (46.5 + 12.)).abs() < 1.);
    }
    assert!((submit.x - cancel.x - 204.).abs() < 1.);
}

#[test]
fn both_button_rows_split_only_the_pixels_left_after_the_spacer() {
    for (scale, pixels) in [(1.75_f32, 720), (1.75, 721), (1.25, 520), (2., 821)] {
        let ctx = Context::default();
        miuix::Palette::LIGHT.apply(&ctx);
        miuix::typography::set_platform_metrics(&ctx, true);
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                vec2(pixels as f32 / scale, 500.),
            )),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&input.viewport_id)
            .unwrap()
            .native_pixels_per_point = Some(scale);
        let mut home = Home::default();
        let mut routes = Routes::default();
        let output = ctx.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let _ = home.catalog(ui, &mut routes, Some("Button"));
            });
        });
        let gap = (12. * scale).round() as i32;
        let first = (pixels - 3 * gap) / 2;
        let row = [(gap, first), (2 * gap + first, pixels - 3 * gap - first)];
        let buttons: Vec<_> = output
            .shapes
            .into_iter()
            .filter_map(|s| {
                let Shape::Path(path) = s.shape else {
                    return None;
                };
                let rect = Rect::from_points(&path.points);
                let width = (rect.width() * scale).round() as i32;
                (path.closed && (width - first).abs() <= 2)
                    .then_some(((rect.left() * scale).round() as i32, width))
            })
            .collect();
        assert_eq!(buttons, [row, row].concat());
    }
}

#[test]
fn independent_plain_and_paged_tabs_keep_the_new_selection_in_view() {
    let mut scene = Scene::section("TabRow");
    assert_eq!(scene.home.horizontal_children().len(), 2);
    let plain = click_position(&scene, "Tab 3", false);
    scene.click(plain);
    assert_eq!(scene.home.tab, 2);
    assert_eq!(scene.home.page, 0);
    let lower = click_position(&scene, "Tab 2", true);
    scene.click(lower);
    assert_eq!(scene.home.tab, 2);
    assert_eq!(scene.home.page, 1);
    scene.label("Content of Tab 2");
    scene.click(scene.label("Tab 5"));
    assert_eq!(scene.home.page, 4);
    scene.click(scene.label("Tab 6"));
    scene.label("Content of Tab 6");
    assert_eq!(scene.home.page, 5);
}

#[test]
fn paged_tab_does_not_flash_the_destination_before_the_page_changes() {
    let mut scene = Scene::section("TabRow");
    scene.ctx.style_mut(|style| style.animation_time = 0.1);
    let ink = |scene: &Scene| {
        scene
            .output
            .shapes
            .iter()
            .rev()
            .find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == "Tab 2" => {
                    Some(t.galley.job.sections[0].format.color)
                }
                _ => None,
            })
            .unwrap()
    };
    let resting = ink(&scene);
    let second = click_position(&scene, "Tab 2", true);
    scene.pointer(second, true);
    scene.pointer(second, false);
    assert_eq!(scene.home.page, 1);
    assert!(scene.home.pager.position() < 0.5);
    assert_eq!(ink(&scene), resting);
    for _ in 0..24 {
        scene.frame(vec![]);
    }
    assert_eq!(scene.home.pager.position(), 1.);
    assert_ne!(ink(&scene), resting);
}

#[test]
fn selection_animates_content_inside_the_card_before_settling() {
    let mut scene = Scene::section("TabRow");
    scene.ctx.style_mut(|style| style.animation_time = 0.1);
    let fifth = scene.label("Tab 5");
    scene.pointer(fifth, true);
    scene.pointer(fifth, false);
    let mut intermediate = false;
    for _ in 0..24 {
        let position = scene.home.pager.position();
        if position > 0. && position < 4. && position.fract() != 0. {
            let view = *scene.home.horizontal_children().last().unwrap();
            let titles = scene
                .output
                .shapes
                .iter()
                .filter(|s| {
                    matches!(&s.shape,
                Shape::Text(t) if t.galley.text().starts_with("Content of Tab "))
                })
                .collect::<Vec<_>>();
            assert_eq!(titles.len(), 2);
            for title in titles {
                assert!(view.contains_rect(title.clip_rect));
            }
            intermediate = true;
        }
        scene.frame(vec![]);
    }
    assert!(intermediate);
    assert_eq!(scene.home.pager.position(), 4.);
    scene.label("Content of Tab 5");
}

fn swipe(scene: &mut Scene, from: Pos2, to: Pos2) {
    for (phase, pos) in [
        (TouchPhase::Start, from),
        (TouchPhase::Move, to),
        (TouchPhase::End, to),
    ] {
        let mut events = vec![
            Event::Touch {
                device_id: TouchDeviceId(1),
                id: TouchId(23),
                phase,
                pos,
                force: None,
            },
            Event::PointerMoved(pos),
        ];
        if phase != TouchPhase::Move {
            events.push(Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: phase == TouchPhase::Start,
                modifiers: Default::default(),
            });
        }
        scene.frame(events);
    }
    scene.settle();
}

#[test]
fn content_swipes_change_only_the_lower_row_and_vertical_drags_do_not_page() {
    let mut scene = Scene::section("TabRow");
    let rect = *scene.home.horizontal_children().last().unwrap();
    assert!(rect.contains(scene.label("Content of Tab 1")));
    let start = rect.right_center() - vec2(8., 0.);
    swipe(&mut scene, start, start - vec2(90., 150.));
    assert_eq!(scene.home.page, 0);
    swipe(&mut scene, start, rect.left_center() + vec2(8., 0.));
    scene.label("Content of Tab 2");
    assert_eq!(scene.home.page, 1);
    assert_eq!(scene.home.tab, 0);
    swipe(&mut scene, rect.left_center() + vec2(8., 0.), start);
    scene.label("Content of Tab 1");
}

#[test]
fn outer_pager_accepts_swipes_outside_the_content_but_yields_to_the_inner_pager() {
    let ctx = Context::default();
    miuix::Palette::LIGHT.apply(&ctx);
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut home = Home::default();
    let mut routes = Routes::default();
    let mut pager = miuix::PagerState::new(0);
    let mut outer = 0;
    let mut time = 0.;
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(420., 840.));
    let mut frame = |events: Vec<Event>| {
        time += 0.05;
        let _ = ctx.run(
            RawInput {
                time: Some(time),
                events,
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                outer = pager.update(
                    ctx,
                    outer,
                    5,
                    screen,
                    Some(miuix::PagerGesture::CrossAxis),
                    false,
                );
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        home.catalog(ui, &mut routes, Some("TabRow"));
                        ui.add_space(900.);
                    });
                });
                for &rect in home.horizontal_children() {
                    pager.register_horizontal_child(rect);
                }
            },
        );
        (
            outer,
            home.page,
            *home.horizontal_children().last().unwrap(),
        )
    };
    frame(vec![]);
    let (_, _, rect) = frame(vec![]);
    let mut swipe = |y| {
        for (phase, x) in [
            (TouchPhase::Start, 365.),
            (TouchPhase::Move, 115.),
            (TouchPhase::End, 65.),
        ] {
            let pos = egui::pos2(x, y);
            let mut events = vec![
                Event::PointerMoved(pos),
                Event::Touch {
                    device_id: TouchDeviceId(7),
                    id: TouchId(1),
                    phase,
                    pos,
                    force: None,
                },
            ];
            if phase != TouchPhase::Move {
                events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: phase == TouchPhase::Start,
                    modifiers: Default::default(),
                });
            }
            frame(events);
        }
        let (outer, inner, _) = frame(vec![]);
        (outer, inner)
    };
    assert_eq!(swipe(rect.center().y), (0, 1));
    assert_eq!(swipe(rect.bottom() + 70.), (1, 1));
}

#[test]
fn wrapping_uses_each_flex_lines_own_height_and_distributes_the_leftover_space() {
    let ctx = Context::default();
    let _ = ctx.run(Default::default(), |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            let area = |width| Rect::from_min_size(Pos2::ZERO, vec2(width, 200.));
            let mut progress = ui.new_child(egui::UiBuilder::new().max_rect(area(210.)));
            let mut cells = Vec::new();
            crate::home::examples_row(
                &mut progress,
                &[30., 30., 30., 30., 30., 30., 30., 20.],
                0.,
                |ui, _| cells.push(ui.max_rect()),
            );
            assert_eq!(cells.len(), 8);
            assert_eq!(cells[6].right(), 210.);
            assert_eq!(cells[7].center(), egui::pos2(105., 40.));
            let mut icons = ui.new_child(egui::UiBuilder::new().max_rect(area(90.)));
            let mut badges = Vec::new();
            crate::home::examples_row(&mut icons, &[28.; 4], 16., |ui, _| {
                badges.push(ui.max_rect())
            });
            assert_eq!(badges[3].top() - badges[0].bottom(), 16.);
            assert_eq!(badges[3].center().x, 45.);
        });
    });
}

#[test]
fn clipping_wrapped_examples_keeps_visible_cell_ids_and_the_next_control_in_place() {
    let ctx = Context::default();
    let render = |clip| {
        let mut seen = Vec::new();
        let mut next = None;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(90., 200.))),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                ui.set_clip_rect(clip);
                crate::home::examples_row(ui, &[28.; 4], 16., |cell, index| {
                    seen.push((index, cell.next_auto_id()));
                });
                next = Some((ui.next_auto_id(), ui.next_widget_position()));
            });
        });
        (seen, next.unwrap())
    };
    let (all, next) = render(Rect::EVERYTHING);
    assert_eq!(all.len(), 4);
    let clip = Rect::from_min_max(egui::pos2(0., 45.), egui::pos2(90., 65.));
    assert_eq!(render(clip), (vec![all[3]], next));
    assert_eq!(render(Rect::NOTHING), (vec![], next));
}

#[test]
fn a_static_progress_track_alone_does_not_start_the_demo_clock() {
    let ctx = Context::default();
    let render = |clip, animated| {
        let mut next = None;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(340., 200.))),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                ui.set_clip_rect(clip);
                crate::home::progress(ui);
                next = Some((ui.next_auto_id(), ui.next_widget_position()));
                let clock = ui.data(|d| d.get_temp::<f64>(ui.id().with("cycle")));
                assert_eq!(clock.is_some(), animated);
            });
        });
        next.unwrap()
    };
    let clip = Rect::from_min_max(egui::pos2(0., 19.), egui::pos2(340., 23.));
    let next = render(clip, false);
    assert_eq!(render(Rect::NOTHING, false), next);
    assert_eq!(render(Rect::EVERYTHING, true), next);
}

#[test]
fn both_breadcrumb_paths_reserve_their_visible_scroll_area() {
    let mut scene = Scene::section("BreadcrumbBar");
    assert_eq!(scene.home.horizontal_children().len(), 2);
    assert!(scene.home.paths.iter().all(|p| p.max_offset() > 0.));
    scene.section = Some("Switch".into());
    scene.settle();
    assert!(scene.home.horizontal_children().is_empty());
}

#[test]
fn switches_keep_their_independent_defaults_and_disabled_values() {
    let mut scene = Scene::section("Switch");
    let mut centers: Vec<_> = scene
        .output
        .shapes
        .iter()
        .filter_map(|s| {
            if let Shape::Path(path) = &s.shape {
                let r = Rect::from_points(&path.points);
                if (r.width() - 49.).abs() < 0.01 && (r.height() - 28.).abs() < 0.01 {
                    return Some(r.center());
                }
            }
            None
        })
        .collect();
    centers.sort_by(|a, b| a.x.total_cmp(&b.x));
    assert_eq!(centers.len(), 4);
    assert_eq!(scene.home.switches, [false, true, false, true]);
    assert!((centers[0].x - 52.5).abs() < 0.01);
    assert!((centers[3].x - 367.5).abs() < 0.01);
    for at in centers {
        scene.click(at);
    }
    assert_eq!(scene.home.switches, [true, false, false, true]);
}

#[test]
fn compact_home_rounds_each_switch_and_checkbox_position_in_physical_pixels() {
    let scale = 1.75;
    let render = |section: &str| {
        let ctx = Context::default();
        miuix::Palette::LIGHT.apply(&ctx);
        let mut fonts = egui::FontDefinitions::default();
        let stack = fonts.families[&egui::FontFamily::Proportional].clone();
        fonts
            .families
            .insert(miuix::typography::FontWeight::Normal.family(), stack);
        ctx.set_fonts(fonts);
        miuix::typography::set_platform_metrics(&ctx, true);
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(720. / scale, 500.))),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&input.viewport_id)
            .unwrap()
            .native_pixels_per_point = Some(scale);
        let mut home = Home::default();
        let mut routes = Routes::default();
        ctx.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                assert!(miuix::typography::uses_platform_metrics(ui));
                let _ = home.catalog(ui, &mut routes, Some(section));
            });
        })
    };
    let centers = |out: &FullOutput, radius: f32, expected: &[f32]| {
        let xs: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Circle(c) if (c.radius * scale - radius).abs() < 0.01 => {
                    Some(c.center.x * scale)
                }
                _ => None,
            })
            .collect();
        assert_eq!(xs.len(), expected.len());
        for (x, &target) in xs.into_iter().zip(expected) {
            assert!((x - target).abs() < 0.08, "{x} vs {target}");
        }
    };
    centers(&render("Switch"), 17.5, &[73.5, 289.5, 430.5, 646.5]);
    let checks = render("Checkbox");
    centers(&checks, 23., &[72., 187., 302., 418., 533., 648.]);
    // Checkbox.kt's trimmed check, followed by the indeterminate segment.
    let mut ticks = checks.shapes.iter().filter_map(|s| match &s.shape {
        Shape::Path(p) if !p.closed && (p.stroke.width * scale - 4.14).abs() < 0.01 => Some(p),
        _ => None,
    });
    let mut caps = checks.shapes.iter().filter_map(|s| match &s.shape {
        Shape::Circle(c) if (c.radius * scale - 2.07).abs() < 0.01 => Some(c.center),
        _ => None,
    });
    for expected in [[179.173, 184.6, 194.961], [293.799, 302., 309.717]] {
        let tick = ticks.next().unwrap();
        assert_eq!(tick.points.len(), 3);
        let start = caps.next().unwrap();
        let end = caps.next().unwrap();
        for (p, x) in [start, tick.points[1], end].into_iter().zip(expected) {
            assert!((p.x * scale - x).abs() < 0.08);
        }
        for (cap, body) in [(start, tick.points[0]), (end, tick.points[2])] {
            assert!((cap.distance(body) * scale - 1.).abs() < 0.01);
            assert!(body.distance(tick.points[1]) < cap.distance(tick.points[1]));
        }
    }
}

#[test]
fn third_checkbox_cycles_mixed_on_off_and_disabled_controls_do_not_change() {
    let mut scene = Scene::section("Checkbox");
    let mut checks: Vec<_> = scene
        .output
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            Shape::Circle(c) if (c.radius - 13.).abs() < 0.01 => Some(c.center),
            _ => None,
        })
        .collect();
    checks.sort_by(|a, b| a.x.total_cmp(&b.x));
    assert_eq!(checks.len(), 6);
    for (on, mixed) in [(true, false), (false, false), (false, true)] {
        scene.click(checks[2]);
        assert_eq!((scene.home.checks[2], scene.home.mixed), (on, mixed));
    }
    for i in [0, 1, 3, 4, 5] {
        scene.click(checks[i]);
    }
    assert_eq!(scene.home.checks, [true, false, false, false, true, false]);
}

#[test]
fn field_limit_counts_utf16_and_done_releases_only_the_active_editor() {
    let mut scene = Scene::section("TextField");
    scene.click(scene.label("State-based (max 20)"));
    let text = "x".repeat(18) + "🍀";
    scene.frame(vec![Event::Paste(text.clone())]);
    assert_eq!(scene.home.fields[2], text);
    scene.frame(vec![Event::Text("1".into())]);
    assert_eq!(scene.home.fields[2], text);
    scene.frame(vec![Event::Key {
        key: egui::Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
    }]);
    scene.frame(vec![Event::Text("2".into())]);
    assert!(scene.ctx.memory(|m| m.focused().is_none()));
    assert_eq!(scene.home.fields[2], text);
    scene.click(scene.label("Placeholder & SingleLine"));
    scene.frame(vec![Event::Text("Last".into())]);
    scene.settle();
    assert_eq!(scene.home.fields[3], "Last");
    assert!(scene.labels("Placeholder & SingleLine").is_empty());
    assert!(scene.home.fields[..2].iter().all(String::is_empty));
}

#[test]
fn secure_fields_toggle_only_the_second_password_and_leave_with_the_pager() {
    let mut scene = Scene::section("SecureTextField");
    let first = scene.label("Password");
    let second = scene.label("With visibility toggle");
    assert!(scene.label("SecureTextField").y < first.y && first.y < second.y);
    for (pos, value) in [(first, "first entry"), (second, "second entry")] {
        scene.click(pos);
        scene.frame(vec![Event::Paste(value.into())]);
        scene.frame(
            [true, false]
                .map(|pressed| Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Default::default(),
                })
                .into(),
        );
        assert!(scene.ctx.memory(|m| m.focused().is_none()));
        assert!(scene.labels(value).is_empty());
    }
    assert_eq!(scene.home.password, "first entry");
    assert_eq!(scene.home.toggle_password.text, "second entry");
    // 12 dp list inset, 8 dp action padding, half of the 40 dp button.
    let toggle = egui::pos2(420. - 12. - 8. - 20., second.y);
    // Inspect the actual release frame. Waiting for another repaint would
    // miss a frame of exposed text after the user requests Hide.
    scene.pointer(toggle, true);
    scene.pointer(toggle, false);
    scene.label("second entry");
    assert!(scene.labels("first entry").is_empty());
    scene.pointer(toggle, true);
    scene.pointer(toggle, false);
    assert!(scene.labels("second entry").is_empty());
    assert!(!scene.home.toggle_password.visible);
    // A host with one pass cannot re-layout on release. It must still
    // schedule the updated action and text for the very next frame.
    scene
        .ctx
        .options_mut(|o| o.max_passes = 1.try_into().unwrap());
    scene.pointer(toggle, true);
    scene.pointer(toggle, false);
    assert!(
        scene.output.viewport_output[&egui::ViewportId::ROOT]
            .repaint_delay
            .is_zero()
    );
    scene.frame(vec![]);
    scene.label("second entry");
    scene.home.retain_search(1.);
    assert!(scene.home.toggle_password.visible);
    scene.home.retain_search(2.);
    assert!(scene.home.password.is_empty());
    assert!(scene.home.toggle_password.text.is_empty());
    assert!(!scene.home.toggle_password.visible);
}

#[test]
fn title_field_accepts_pasted_lines_while_the_placeholder_field_stays_single_line() {
    let mut scene = Scene::section("TextField");
    let last = "Placeholder & SingleLine";
    let initial = scene.label(last).y;
    scene.click(scene.label("With title"));
    let message = "First\nSecond\nThird";
    scene.frame(vec![Event::Paste(message.into())]);
    scene.settle();
    assert_eq!(scene.home.fields[1], message);
    assert!(scene.label(last).y > initial);
    scene.frame(vec![Event::Key {
        key: egui::Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
    }]);
    assert!(scene.ctx.memory(|m| m.focused().is_none()));
    assert_eq!(scene.home.fields[1], message);
    scene.click(scene.label(last));
    scene.frame(vec![Event::Paste(message.into())]);
    assert!(!scene.home.fields[3].contains('\n'));
    assert!(scene.home.fields[3].contains("Third"));
}

#[test]
fn progress_section_has_seven_tracks_seven_rings_and_one_orbit() {
    let scene = Scene::section("ProgressIndicator");
    let mut tracks = vec![];
    let mut rings = 0;
    let mut orbit = 0;
    for s in &scene.output.shapes {
        match &s.shape {
            Shape::Path(p) if p.fill == miuix::Palette::LIGHT.track => {
                let r = Rect::from_points(&p.points);
                if (r.width() - 390.).abs() < 0.01 {
                    tracks.push(r);
                }
            }
            Shape::Circle(c)
                if c.radius == 13. && c.stroke.color == miuix::Palette::LIGHT.track =>
            {
                rings += 1
            }
            Shape::Circle(c) if c.radius == 2. && c.fill == egui::Color32::from_gray(0x88) => {
                orbit += 1
            }
            _ => {}
        }
    }
    assert_eq!((tracks.len(), rings, orbit), (7, 7, 1));
    for (i, track) in tracks.iter().enumerate() {
        assert!((track.left() - 15.).abs() < 0.01);
        assert!((track.top() - tracks[0].top() - 18. * i as f32).abs() < 0.01);
    }
}

#[test]
fn badge_icons_keep_the_upstream_order_and_spacing() {
    let scene = Scene::section("Badge");
    let labels = ["8", "99+", "5"].map(|s| scene.label(s));
    assert!(labels[0].x < labels[1].x && labels[1].x < labels[2].x);
    assert_eq!(labels[0].y, labels[2].y);
    // The shorter labels have equal width. The icon cells are 28dp wide,
    // separated by (420 - 48 - 4*28) / 5 = 52dp.
    assert!((labels[2].x - labels[0].x - 160.).abs() < 1.);
}
