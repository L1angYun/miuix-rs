// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{
    CentralPanel, Context, Event, Frame, Modifiers, MouseWheelUnit, PointerButton, Pos2, RawInput,
    pos2,
};

const INSIDE: Pos2 = pos2(240., 360.);
const OUTSIDE: Pos2 = pos2(480., 360.);

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

struct Page {
    ctx: Context,
    time: f64,
    glass: bool,
    title: &'static str,
    width: f32,
    origin: f32,
    back: bool,
    dragged: bool,
    thumb: Option<Rect>,
    cover: Option<Rect>,
    jump: Option<f32>,
    motion: TitleMotion,
}

impl Page {
    fn new(glass: bool) -> Self {
        let mut page = Self {
            ctx: Context::default(),
            time: 0.,
            glass,
            title: "Texture Blur",
            width: 420.,
            origin: 0.,
            back: false,
            dragged: false,
            thumb: None,
            cover: None,
            jump: None,
            motion: TitleMotion::default(),
        };
        page.wait(0.);
        page.wait(0.02);
        page
    }

    fn frame(&mut self, dt: f64, events: Vec<Event>) {
        self.time += dt;
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                vec2(self.width.max(540.), 760.),
            )),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let _ = self.ctx.run(raw, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let mut child = ui.new_child(
                    UiBuilder::new()
                        .max_rect(Rect::from_min_size(Pos2::ZERO, vec2(self.width, 760.))),
                );
                let route = "Texture Blur";
                let scroll = child.make_persistent_id(Id::new(route));
                self.back = Header::unobstructed(true, self.glass, true).show(
                    &mut child,
                    route,
                    self.title,
                    |list| {
                        self.origin = list.next_widget_position().y;
                        let (_, hit) = list
                            .allocate_exact_size(vec2(self.width, 1900.), Sense::click_and_drag());
                        self.dragged |= hit.dragged();
                        if let Some(y) = self.jump.take() {
                            let mut target = list.min_rect();
                            target.min.y += y;
                            list.scroll_to_rect_animation(
                                target,
                                Some(egui::Align::Min),
                                egui::style::ScrollAnimation::none(),
                            );
                        }
                        None
                    },
                );
                let wide = crate::demo::Demo::is_wide_screen(ctx);
                let header = child.id().with(Id::new(("component-header", wide)));
                self.cover = ctx.read_response(header.with("cover")).map(|r| r.rect);
                let key = child.make_persistent_id(("title-motion", route));
                self.motion = ctx.data(|d| d.get_temp(key)).unwrap();
                self.thumb = ctx
                    .read_response(scroll.with("miuix-thumb"))
                    .map(|r| r.rect);
            });
        });
    }

    fn wait(&mut self, dt: f64) {
        self.frame(dt, vec![]);
    }

    fn wheel(&mut self, pos: Pos2, y: f32) {
        self.frame(
            0.01,
            vec![
                Event::PointerMoved(pos),
                Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta: vec2(0., y),
                    modifiers: Modifiers::NONE,
                },
            ],
        );
    }
}

#[test]
fn jumping_to_an_item_only_moves_the_list_until_a_real_scroll_collapses_the_header() {
    for glass in [false, true] {
        let mut page = Page::new(glass);
        let initial = page.origin;
        let travel = page.motion.state.travel();
        assert!(travel > 10.);
        page.jump = Some(440.);
        page.wait(0.02);
        page.wait(0.02);
        page.wait(0.4);
        let section = page.origin;
        assert!((initial - section - 440.).abs() < 1.);
        assert_eq!(page.motion.state.collapsed_fraction(), 0.);
        assert!((page.motion.list_only - 440.).abs() < 1.);
        // Scrolling toward the start consumes body travel first.
        page.wheel(INSIDE, 9.);
        page.wait(0.02);
        assert!(page.origin > section);
        assert_eq!(page.motion.state.collapsed_fraction(), 0.);
        // The other direction consumes the expanded title first.
        for _ in 0..12 {
            page.wheel(INSIDE, -10.);
            page.wait(0.02);
        }
        assert_eq!(page.motion.state.collapsed_fraction(), 1.);
        assert_eq!(page.motion.list_only, 0.);
        assert!(initial - page.origin > 440. + travel);
    }
}

#[test]
fn partial_title_keeps_its_painted_height_and_timer_on_the_jump_frame() {
    for glass in [false, true] {
        let mut page = Page::new(glass);
        page.wheel(INSIDE, -6.);
        page.wait(0.01);
        let partial = page.cover.unwrap();
        let deadline = page.motion.state.settle_deadline().unwrap();
        page.jump = Some(440.);
        page.wait(0.01);
        page.wait(0.01);
        assert_eq!(page.cover.unwrap(), partial);
        assert_eq!(page.motion.state.height_offset(), -6.);
        assert!((page.motion.list_only - 434.).abs() < 1.);
        assert_eq!(page.motion.state.settle_deadline(), Some(deadline));
        page.wheel(INSIDE, 6.);
        assert_eq!(page.motion.state.height_offset(), -6.);
        assert_eq!(page.motion.state.settle_deadline(), Some(deadline));
    }
}

#[test]
fn a_wheel_on_the_target_frame_only_charges_the_consumed_tick_to_the_title() {
    for glass in [false, true] {
        for (cursor, collapse) in [(INSIDE, 6.), (OUTSIDE, 0.)] {
            let mut page = Page::new(glass);
            let initial = page.origin;
            page.jump = Some(440.);
            page.wait(0.01);
            page.wheel(cursor, -6.);
            page.wait(0.01);
            assert!((initial - page.origin - 440. - collapse).abs() < 1.);
            assert_eq!(page.motion.state.height_offset(), -collapse);
            assert!((page.motion.list_only - 440.).abs() < 1.);
        }
    }
}

#[test]
fn releasing_an_unrelated_pointer_does_not_hide_a_jump() {
    let mut page = Page::new(false);
    page.jump = Some(440.);
    page.frame(
        0.01,
        vec![Event::PointerMoved(OUTSIDE), button(OUTSIDE, true)],
    );
    page.frame(0.01, vec![button(OUTSIDE, false)]);
    assert_eq!(page.motion.state.height_offset(), 0.);
    assert!((page.motion.list_only - 440.).abs() < 1.);
}

#[cfg(target_os = "windows")]
#[test]
fn a_jump_supersedes_the_pending_line_wheel_trajectory() {
    let mut page = Page::new(true);
    let initial = page.origin;
    page.frame(
        0.01,
        vec![
            Event::PointerMoved(INSIDE),
            Event::MouseWheel {
                unit: MouseWheelUnit::Line,
                delta: vec2(0., -1.),
                modifiers: Modifiers::NONE,
            },
        ],
    );
    page.jump = Some(440.);
    page.wait(0.01);
    page.wait(0.01);
    let title = page.motion.state.height_offset();
    assert!(page.motion.list_only > 0.);
    page.wait(0.02);
    assert_eq!(page.motion.state.height_offset(), title);
    assert!((initial - page.origin - 440.).abs() < 1.);
}

#[test]
fn a_list_only_jump_survives_pinning_until_a_nested_scroll_moves_the_body() {
    for glass in [false, true] {
        for jump_while_pinned in [false, true] {
            let mut page = Page::new(glass);
            let expanded = page.origin;
            if jump_while_pinned {
                page.width = 900.;
                page.wait(0.01);
            }
            page.jump = Some(440.);
            page.wait(0.01);
            page.wait(0.01);
            page.width = 900.;
            page.wait(0.01);
            assert_eq!(page.motion.state.travel(), 0.);
            assert_eq!(page.motion.state.content_offset(), 0.);
            page.width = 420.;
            page.wait(0.01);
            assert_eq!(page.motion.state.collapsed_fraction(), 0.);
            assert!((expanded - page.origin - 440.).abs() < 1.);
        }
    }
}

#[test]
fn header_shields_drag_targets_but_preserves_wheel_and_back() {
    for glass in [false, true] {
        let mut page = Page::new(glass);
        let covered = pos2(210., 28.);
        page.wheel(covered, -225.);
        for _ in 0..12 {
            page.wait(0.05);
        }
        assert!(page.origin < 0., "wheel over header must scroll the list");
        for to in [pos2(90., 28.), pos2(210., 170.)] {
            page.frame(
                0.02,
                vec![Event::PointerMoved(covered), button(covered, true)],
            );
            page.frame(0.02, vec![Event::PointerMoved(to)]);
            page.frame(0.02, vec![button(to, false)]);
            assert!(!page.dragged, "glass={glass}, to={to:?}");
        }
        let back = pos2(32., 30.);
        page.frame(0.02, vec![Event::PointerMoved(back), button(back, true)]);
        page.frame(0.02, vec![button(back, false)]);
        assert!(page.back);
        page.frame(
            0.02,
            vec![Event::PointerMoved(INSIDE), button(INSIDE, true)],
        );
        page.frame(0.02, vec![Event::PointerMoved(INSIDE + vec2(80., 0.))]);
        assert!(
            page.dragged,
            "the same control remains draggable outside the header"
        );
    }
}

#[test]
fn stationary_press_does_not_start_the_wheel_snap_early() {
    let mut page = Page::new(true);
    let expanded = page.origin;
    page.wheel(INSIDE, -6.);
    page.wait(0.025);
    assert!((expanded - page.origin - 6.).abs() < 0.1);
    let partial = page.origin;
    page.frame(
        0.025,
        vec![Event::PointerMoved(OUTSIDE), button(OUTSIDE, true)],
    );
    page.frame(0.01, vec![button(OUTSIDE, false)]);
    page.wait(0.07);
    assert_eq!(page.origin, partial);
    page.wait(0.07);
    page.wait(0.4);
    assert_eq!(page.origin, expanded);
}

#[test]
fn scrolling_a_sibling_does_not_postpone_the_title_snap() {
    let mut page = Page::new(false);
    page.wheel(INSIDE, -6.);
    page.wait(0.14);
    let partial = page.origin;
    page.wheel(OUTSIDE, -6.);
    page.wait(0.05);
    page.wait(0.06);
    assert!(page.origin > partial + 1.);
}

#[test]
fn preferences_end_keeps_wrapped_titles_collapsed_through_resize_and_repeated_discard() {
    use crate::routes::snapshots::targets;
    use miuix::typography::MeshLabels;

    const PAGE: &str = "Preferences";
    const WRAPPED: &str = "Preferences 偏好设置 Réglages supplémentaires";
    let ctx = Context::default();
    let _gallery = crate::gallery::Gallery::new(&ctx, false);
    miuix::typography::set_platform_metrics(&ctx, true);
    ctx.options_mut(|o| o.max_passes = 3.try_into().unwrap());
    let mut examples = crate::examples::Examples::default();
    let mut at = 0.;
    let mut draw = |title: &str, width: f32, scale: f32, dt: f64, end: bool| {
        at += dt;
        examples.preferences_end = end;
        let mut raw = RawInput {
            time: Some(at),
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 840.))),
            ..Default::default()
        };
        raw.viewports
            .get_mut(&raw.viewport_id)
            .unwrap()
            .native_pixels_per_point = Some(scale);
        let mut passes = Vec::new();
        let (output, labels) = MeshLabels::capture(|| {
            ctx.run(raw, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let bar = Header::unobstructed(true, true, true);
                    let (fixed, travel) = bar.dimensions(ui, title, false);
                    let key = ui.make_persistent_id(("title-motion", PAGE));
                    let cover = ui
                        .id()
                        .with(Id::new(("component-header", false)))
                        .with("cover");
                    let mut origin = 0.;
                    bar.show(ui, PAGE, title, |list| {
                        origin = list.next_widget_position().y;
                        examples.show_content(list, PAGE).page_edge
                    });
                    let motion = ctx.data(|data| data.get_temp::<TitleMotion>(key)).unwrap();
                    // A discard may suppress painting and leave only last frame's
                    // hit list. Read cover bounds on visible passes.
                    let height = (!ctx.will_discard()).then(|| {
                        ctx.read_response(cover)
                            .expect("visible header")
                            .rect
                            .height()
                    });
                    passes.push((origin, height, fixed, travel, motion));
                });
                if passes.len() < 3 {
                    ctx.request_discard("repeat route layout at the same frame time");
                }
            })
        });
        assert_eq!(passes.len(), 3);
        assert!(!examples.preferences_end);
        let (_, height, fixed, travel, _) = passes[2];
        assert!(height.is_some());
        let positions = targets(&output, &labels, title).collect::<Vec<_>>();
        if at == 0. {
            assert_eq!(positions.len(), 1);
            assert!(positions[0].y > fixed && positions[0].y < fixed + travel);
        } else {
            for (pass, (origin, height, fixed, travel, motion)) in passes.into_iter().enumerate() {
                assert_eq!(motion.state.collapsed_fraction(), 1.);
                assert!(motion.state.content_offset() < 0.);
                assert_eq!(motion.list_only, 0.);
                // End fires after the first pass painted the original rows.
                if end && pass == 0 {
                    assert!((origin - fixed - travel).abs() < 1.);
                    if let Some(height) = height {
                        assert!((height - fixed - travel).abs() < 1.);
                    }
                } else {
                    assert!(origin < 0.);
                    if let Some(height) = height {
                        assert!((height - fixed).abs() < 1.);
                    }
                }
            }
            // The compact spring can be transparent on its launch frame.
            assert!(positions.iter().all(|p| p.y < fixed));
            if dt > 0.5 {
                assert_eq!(positions.len(), 1);
                // Once settled the compact label clears the Back slot.
                let button_end = GlassTopAppBar::HORIZONTAL_PADDING + GlassTopAppBar::BUTTON_SIZE;
                assert!(positions[0].x > button_end && positions[0].x < width);
                if title == PAGE {
                    // Mesh bounds measure ink, not the advance of the galley.
                    assert!((positions[0].x - width * 0.5).abs() < 4.);
                }
            }
        }
        travel
    };
    let single = draw(PAGE, 420., 1.75, 0., false);
    draw(PAGE, 420., 1.75, 0.04, true);
    draw(PAGE, 420., 1.75, 0.04, false);
    draw(PAGE, 420., 1.75, 0.65, false);
    for scale in [0.875, 1.125, 1.75] {
        let wrapped = draw(WRAPPED, 260., scale, 0.04, false);
        assert!(wrapped > single * 1.5);
        draw(WRAPPED, 260., scale, 0.04, false);
        draw(WRAPPED, 260., scale, 0.04, false);
        draw(WRAPPED, 260., scale, 0.65, false);
        draw(PAGE, 420., scale, 0.04, false);
    }
}

#[test]
fn a_wrapped_title_keeps_the_whole_scrollbar_below_the_content_inset() {
    let mut page = Page::new(true);
    page.title = "Progressive Blur with an intentionally long title for a narrow page";
    page.width = 218.;
    page.wait(0.02);
    let start = page.origin + 12.;
    assert!(start > 127.);
    let thumb = page.thumb.unwrap();
    assert!(
        (thumb.top() - start).abs() < 1.,
        "{thumb:?}, content={start}"
    );
}

#[test]
fn a_new_narrow_title_limit_preserves_partial_collapse() {
    let mut page = Page::new(true);
    page.title = "Progressive Blur";
    page.wait(0.02);
    page.wheel(INSIDE, -6.);
    page.wait(0.03);
    page.width = 180.;
    page.wait(0.02);
    let partial = page.origin;
    page.wait(0.32);
    page.wait(0.3);
    assert!((page.origin - partial - 6.).abs() < 0.1);
}

#[test]
fn returning_from_the_pinned_bar_reopens_a_title_when_only_the_title_had_scrolled() {
    // TopAppBar.kt restores from contentOffset, which is zero until the
    // list itself starts scrolling. Cover the exact boundary separately.
    let mut page = Page::new(true);
    let expanded = page.origin;
    let mut remaining = expanded - 64.;
    while remaining > 0. {
        let step = remaining.min(6.);
        page.wheel(INSIDE, -step);
        remaining -= step;
    }
    page.wait(0.01);
    assert_eq!(page.origin, 64.);
    page.width = 900.;
    page.wait(0.02);
    assert_eq!(page.origin, 64.);
    page.width = 420.;
    page.wait(0.02);
    assert_eq!(page.origin, expanded);
}

#[test]
fn platform_title_travel_is_an_integer_pixel_distance_for_both_materials() {
    let ctx = Context::default();
    let mut fonts = egui::FontDefinitions::default();
    fonts.families.insert(
        miuix::typography::FontWeight::Normal.family(),
        fonts.families[&egui::FontFamily::Proportional].clone(),
    );
    ctx.set_fonts(fonts);
    miuix::typography::set_platform_metrics(&ctx, true);
    let mut input = RawInput::default();
    let scale = 1.75_f32;
    input
        .viewports
        .get_mut(&input.viewport_id)
        .unwrap()
        .native_pixels_per_point = Some(scale);
    let _ = ctx.run(input, |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            ui.set_width(360.);
            let title = "Wrapped\nheader";
            for glass in [false, true] {
                let (fixed, travel) = bar_dimensions(ui, title, "", 8., glass, false);
                let pixels = travel * scale;
                assert!(pixels > 0.);
                assert!((pixels - pixels.round()).abs() < 0.001);
                assert_eq!(bar_dimensions(ui, title, "", 8., glass, true), (fixed, 0.));
                let large = if glass {
                    GlassTopAppBar::new(title).expanded_height(ui)
                } else {
                    8. + TopAppBar::new(title).expanded_height(ui)
                };
                assert_eq!(((large - fixed) * scale).round(), pixels.round());
            }
        });
    });
}

#[test]
fn clipped_header_keeps_list_geometry_without_painting_titles_or_material() {
    for glass in [false, true] {
        let ctx = Context::default();
        let sample = |clip_top| {
            let mut origin = 0.;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 720.))),
                ..Default::default()
            };
            let out = ctx.run(input, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let mut clip = ui.max_rect();
                    clip.min.y = clip_top;
                    ui.shrink_clip_rect(clip);
                    Header::unobstructed(true, glass, true).show(
                        ui,
                        "Text",
                        "Detail title",
                        |list| {
                            origin = list.next_widget_position().y;
                            list.add_space(1800.);
                            None
                        },
                    );
                });
            });
            let title = out.shapes.iter().any(
                |s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "Detail title"),
            );
            (origin, title)
        };
        let (origin, shown) = sample(0.);
        assert!(shown);
        assert_eq!(
            sample(origin + GlassTopAppBar::PROGRESSIVE_BLUR_OVERHANG + 1.),
            (origin, false)
        );
        assert_eq!(sample(0.), (origin, true));
    }
}

#[test]
fn a_collapsed_glass_header_skips_large_text_layout_until_it_reopens() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let _ = ctx.run(Default::default(), |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            let mut count = |offset, large: &str| {
                let bar = GlassTopAppBar::new("Small")
                    .large_title(large)
                    .title_blur_radius(0.);
                glass_scroll(bar, offset, 42., true).show(ui, |_| {}, |_| {});
                ui.fonts(|fonts| fonts.num_galleys_in_cache())
            };
            let compact = count(42., "Initial heading");
            assert_eq!(count(90., "Replacement heading"), compact);
            assert!(count(0., "Replacement heading") > compact);
        });
    });
}
