// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{CentralPanel, Context, Frame, RawInput, ScrollArea};
use miuix::typography::FontWeight;

fn context(desktop: bool) -> Context {
    let ctx = Context::default();
    let mut fonts = egui::FontDefinitions::default();
    let stack = fonts.families[&egui::FontFamily::Proportional].clone();
    for weight in [FontWeight::Normal, FontWeight::Bold] {
        fonts.families.insert(weight.family(), stack.clone());
    }
    ctx.set_fonts(fonts);
    typography::set_platform_metrics(&ctx, desktop);
    ctx.style_mut(|style| style.animation_time = 0.);
    ctx
}

fn input() -> RawInput {
    let mut raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(720., 1563.) / 1.75)),
        ..Default::default()
    };
    raw.viewports
        .get_mut(&egui::ViewportId::ROOT)
        .unwrap()
        .native_pixels_per_point = Some(1.75);
    raw
}

#[test]
fn desktop_and_mobile_measure_the_same_spacer_as_their_rendered_labels() {
    for (desktop, inset) in [(true, 8.), (false, 80. / 1.75)] {
        let ctx = context(desktop);
        let mut settings = Settings::new(false);
        settings.sub = 2;
        settings.set_about_inset(inset);
        let output = ctx.run(input(), |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                assert_eq!(typography::uses_platform_metrics(ui), desktop);
                let header = Header::measure(ui, inset, Colors::of(ui), None);
                let px = |v: f32| (v * ui.pixels_per_point()).round() as i32;
                assert_eq!(px(header.bar.height()), px(inset) + px(52.) + px(4.));
                assert_eq!(
                    px(header.logo.y),
                    px(header.bar.height()) + px(92.) + px(44.)
                );
                let height = |style: TextStyle| {
                    let line = style.line_height_for(ui);
                    if desktop {
                        px(line)
                    } else {
                        let baseline = line * 0.5 + style.font_size * 0.365;
                        ((baseline * 1.75).ceil() + ((line - baseline) * 1.75).ceil()) as i32
                    }
                };
                assert_eq!(
                    px(header.title.size().y),
                    height(TextStyle::new(35.).bold())
                );
                assert_eq!(px(header.version.size().y), height(TextStyle::new(14.)));
                let spacer = px(92.)
                    + px(88.)
                    + px(12.)
                    + px(header.title.size().y)
                    + px(5.)
                    + px(header.version.size().y)
                    + px(126.);
                assert_eq!(px(header.spacer), spacer);
                let list = ScrollArea::vertical().show(ui, |ui| settings.show(ui));
                assert_eq!(
                    ((list.content_size.y - list.inner_rect.height()) * 1.75).round() as i32,
                    spacer
                );
            });
        });
        for label in [NAME, VERSION, "View Source", "GPL-3.0-only"] {
            assert!(
                output.shapes.iter().any(
                    |shape| matches!(&shape.shape, Shape::Text(text) if text.galley.text() == label)
                ),
                "{label}"
            );
        }
    }
}

#[test]
fn launcher_centers_before_scaling_and_respects_the_page_corner_setting() {
    let ctx = context(true);
    let mut settings = Settings::new(false);
    settings.sub = 2;
    let mut draw = |width, smooth| {
        let mut raw = input();
        raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 1563.) / 1.75));
        let output = ctx.run(raw, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                miuix::Squircle::new(smooth).scope(ui, |ui| settings.show(ui));
            });
        });
        let logo = ctx
            .data(|d| d.get_temp::<egui::TextureHandle>(egui::Id::new("about.launcher")))
            .unwrap()
            .id();
        output
            .shapes
            .into_iter()
            .find_map(|s| match s.shape {
                Shape::Mesh(mesh) if mesh.texture_id == logo => Some(mesh),
                _ => None,
            })
            .expect("about launcher")
    };
    let even = draw(720., true);
    let odd = draw(721., true);
    let rounded = draw(721., false);
    for (tile, center) in [(&even, 360.), (&odd, 361.), (&rounded, 361.)] {
        assert!((tile.calc_bounds().center().x * 1.75 - center).abs() < 0.001);
    }
    assert_eq!(odd.texture_id, rounded.texture_id);
    assert_ne!(odd.vertices, rounded.vertices);
}

#[test]
fn narrow_about_links_wrap_the_full_value_in_the_scoped_body_size() {
    for desktop in [false, true] {
        let ctx = context(desktop);
        let mut raw = input();
        raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(176., 340.)));
        let mut row = Rect::NOTHING;
        let out = ctx.run(raw, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let mut styles = typography::TextStyles::of(ui);
                styles.body2 = TextStyle::new(21.);
                styles.scope(ui, |ui| {
                    let response = link(ui, "License", "GPL-3.0-only");
                    assert!(response.sense.senses_click());
                    row = response.rect;
                });
            });
        });
        let (text, clip) = out
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                Shape::Text(t) if t.galley.text() == "GPL-3.0-only" => {
                    Some((&t.galley, shape.clip_rect))
                }
                _ => None,
            })
            .unwrap();
        assert_eq!(text.job.sections[0].format.font_id.size, 21.);
        assert!(text.rows.len() > 1 && !text.elided);
        assert!(row.expand(0.02).contains_rect(clip));
        assert!((text.size().y - clip.height()).abs() < 1.);
    }
}

#[test]
fn glass_band_tracks_initial_scroll_but_classic_blur_waits_for_the_last_pixel() {
    fn uses(shape: &Shape, texture: egui::TextureId) -> bool {
        match shape {
            Shape::Mesh(m) => m.texture_id == texture,
            Shape::Vec(v) => v.iter().any(|s| uses(s, texture)),
            _ => false,
        }
    }
    for glass in [false, true] {
        let ctx = context(true);
        let mut settings = Settings::new(false);
        settings.sub = 2;
        settings.blur = true;
        settings.glass_top = glass;
        settings.set_about_inset(8.);
        let mut range = 0.;
        for (fraction, title) in [
            (0., false),
            (0.1, false),
            (0.46, true),
            (1., true),
            (0.44, false),
            (0., false),
        ] {
            let output = ctx.run(input(), |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let out = ScrollArea::vertical()
                        .vertical_scroll_offset(fraction * range)
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .auto_shrink([false, false])
                        .show(ui, |ui| settings.show(ui));
                    range = out.content_size.y - out.inner_rect.height();
                });
            });
            let texture = |id| output.shapes.iter().any(|clip| uses(&clip.shape, id));
            assert_eq!(
                texture(crate::gpu::NAV_BLUR),
                !glass && fraction == 1.,
                "classic at {fraction}"
            );
            assert_eq!(
                texture(egui::TextureId::User(u64::MAX - 3)),
                glass && fraction > 0.,
                "glass at {fraction}"
            );
            assert_eq!(
                output
                    .shapes
                    .iter()
                    .any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == "About")),
                title
            );
        }
    }
}

#[test]
fn expanded_glass_rail_samples_the_full_about_background_before_drawing_itself() {
    use egui::{TextureId, epaint::Primitive};
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(1280., 800.));
    for dark in [false, true] {
        let ctx = context(true);
        let mut demo = crate::demo::Demo::new(6, dark, false);
        let mut canvas = Rect::NOTHING;
        let mut frame = || {
            ctx.run(
                RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    // Even a full-width effect must leave the host caption alone.
                    egui::TopBottomPanel::top("caption")
                        .exact_height(30.)
                        .show(ctx, |_| {});
                    canvas = ctx.available_rect();
                    demo.show(ctx);
                },
            )
        };
        let _ = frame();
        let output = frame();
        let logo = ctx
            .data(|d| d.get_temp::<egui::TextureHandle>(egui::Id::new("about.launcher")))
            .unwrap()
            .id();
        let parts = ctx.tessellate(output.shapes, output.pixels_per_point);
        let mut fields = Vec::new();
        let mut sidebar = None;
        let mut logo_center = None;
        let inset = miuix::GlassNavigationRail::expanded_inset();
        for (index, part) in parts.iter().enumerate() {
            if let Primitive::Mesh(mesh) = &part.primitive {
                let bounds = mesh.calc_bounds();
                if mesh.texture_id == TextureId::User(u64::MAX - 8) {
                    fields.push(index);
                    assert_eq!(part.clip_rect, canvas);
                    assert_eq!(bounds, canvas);
                } else if mesh.texture_id == TextureId::User(u64::MAX - 1)
                    && bounds.center().x < inset
                {
                    sidebar.get_or_insert(index);
                } else if mesh.texture_id == logo {
                    logo_center = Some(bounds.center().x);
                    assert!(part.clip_rect.left() >= inset - 1.);
                }
            }
        }
        assert_eq!(fields.len(), 1);
        assert!(fields[0] < sidebar.expect("glass rail did not sample the background"));
        assert_eq!(logo_center, Some(canvas.center().x + inset * 0.5));
    }
}

#[test]
fn a_regular_sidebar_and_partially_clipped_page_keep_their_original_clips() {
    let ctx = context(true);
    let mut settings = Settings::new(false);
    settings.sub = 2;
    settings.wide = true;
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(1280., 800.));
    let body = Rect::from_min_max(pos2(240., 0.), screen.max);
    for (window, right) in [(None, screen.right()), (Some(screen), 1050.)] {
        settings.set_about_background(window);
        let output = ctx.run(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let mut host = ui.new_child(egui::UiBuilder::new().max_rect(body));
                    host.shrink_clip_rect(Rect::from_min_max(body.min, pos2(right, body.bottom())));
                    ScrollArea::vertical()
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .auto_shrink([false, false])
                        .show(&mut host, |ui| settings.show(ui));
                });
            },
        );
        let clip = output
            .shapes
            .iter()
            .find_map(|part| match &part.shape {
                Shape::Mesh(mesh) if mesh.texture_id == egui::TextureId::User(u64::MAX - 8) => {
                    Some(part.clip_rect)
                }
                _ => None,
            })
            .unwrap();
        assert_eq!(clip.left(), body.left());
        assert_eq!(clip.right(), right);
    }
}

#[test]
fn collapsed_pill_keeps_the_pinned_title_between_the_back_button_and_rail() {
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(900., 700.));
    for glass in [false, true] {
        let ctx = context(true);
        let mut settings = Settings::new(false);
        settings.sub = 2;
        settings.wide = true;
        settings.glass_top = glass;
        settings.set_about_inset(8.);
        let mut frame = |start| {
            settings.set_about_chrome(start);
            let output = ctx.run(
                RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        ScrollArea::vertical()
                            .vertical_scroll_offset(240.)
                            .scroll_bar_visibility(
                                egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                            )
                            .auto_shrink([false, false])
                            .show(ui, |ui| settings.show(ui));
                    });
                },
            );
            output.shapes.iter().find_map(|s| match &s.shape {
                Shape::Text(text) if text.galley.text() == "About" => {
                    Some(text.visual_bounding_rect())
                }
                _ => None,
            })
        };
        let left = frame(Some(244.)).expect("title fits before the capsule");
        assert!(
            left.left() >= 66. && left.right() <= 244. - 12.,
            "{glass}: {left:?}"
        );
        assert!(frame(Some(120.)).is_none());
        let center = frame(None).expect("centered title");
        assert!((center.center().x - screen.center().x).abs() <= 2.);
    }
}
