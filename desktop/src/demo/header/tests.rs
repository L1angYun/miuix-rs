// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
use super::*;

fn scaled_settings_type(ctx: &Context) {
    use miuix::typography::{TextStyle, TextStyles};

    TextStyles {
        title1: TextStyle::new(64.),
        title3: TextStyle::new(40.),
        body2: TextStyle::new(28.),
        ..Default::default()
    }
    .apply(ctx);
}

#[test]
fn scaled_settings_subtitle_limits_height_without_shortening_title_travel() {
    let ctx = Context::default();
    scaled_settings_type(&ctx);
    let _ = ctx.run(Default::default(), |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            ui.set_width(360.);
            for glass in [false, true] {
                let header = PrimaryHeader {
                    page: 4,
                    sub: 0,
                    enabled: true,
                    wide: false,
                    glass,
                    blur: false,
                    primary_title_alpha: 1.,
                    center_obstruction_start: None,
                    inset: 8.,
                    bottom: 0.,
                };
                let layout = header.layout(ui);
                let bar = TopAppBar::new(header.title()).subtitle(header.subtitle());
                let travel = bar.title_travel(ui);
                let expanded = if glass {
                    header.glass_bar().expanded_height(ui)
                } else {
                    header.inset + bar.expanded_height(ui)
                };
                let pinned = PrimaryHeader {
                    wide: true,
                    ..header
                }
                .layout(ui);
                assert!(expanded - pinned.fixed < travel);
                assert_eq!(layout.travel, travel);
                assert_eq!(layout.height(0.), expanded);
                assert_eq!(layout.height(travel), pinned.fixed);
                assert_eq!(pinned.travel, 0.);
                let plateau = (layout.height_change + travel) * 0.5;
                for offset in [0., layout.height_change, plateau, travel, travel + 7.] {
                    let first_row = layout.list_padding(offset) - offset;
                    let body = (offset - travel).max(0.);
                    assert!((first_row - (layout.height(offset) - body)).abs() < 0.02);
                }
            }
        });
    });
}

#[test]
fn settings_first_row_follows_the_compact_subtitle_through_collapse_and_resize() {
    for glass in [false, true] {
        let mut page = Page::new(4, glass);
        scaled_settings_type(&page.ctx);
        page.ctx.style_mut(|s| s.animation_time = 0.);
        page.head.wide = true;
        page.frame(0.02, vec![]);
        let pinned = page.origin;
        page.head.wide = false;
        page.frame(0.02, vec![]);
        let shrink = page.origin - pinned;
        assert!(shrink > 0.);

        // Leave the title partly collapsed and let the idle snap consume
        // the remaining travel. The body itself has not scrolled yet.
        for _ in 0..(shrink / 6.) as usize {
            page.scroll(-6.);
        }
        page.frame(0.25, vec![]);
        page.frame(0.35, vec![]);
        assert!((page.origin - pinned).abs() < 0.1);

        page.scroll(-6.);
        assert!((page.origin - (pinned - 6.)).abs() < 0.1);
        let width = page.host.width();
        page.host.max.x = page.host.left() + 90.;
        page.frame(0.02, vec![]);
        let wrapped = page.origin;
        assert!(wrapped > pinned);
        page.head.wide = true;
        page.frame(0.02, vec![]);
        assert!((page.origin - wrapped).abs() < 0.1);
        page.head.wide = false;
        page.host.max.x = page.host.left() + width;
        page.frame(0.02, vec![]);
        assert!((page.origin - (pinned - 6.)).abs() < 0.1);
    }
}

#[test]
fn only_main_settings_has_a_subtitle() {
    let mut header = PrimaryHeader {
        page: 4,
        sub: 0,
        enabled: true,
        wide: false,
        glass: true,
        blur: false,
        primary_title_alpha: 1.,
        center_obstruction_start: None,
        inset: 8.,
        bottom: 0.,
    };
    assert!(header.subtitle().starts_with('v'));
    for sub in 1..=3 {
        header.sub = sub;
        assert_eq!(header.subtitle(), "");
    }
}

use egui::{
    CentralPanel, Context, Event, Frame, FullOutput, Id, Modifiers, MouseWheelUnit, PointerButton,
    Pos2, RawInput, Shape, TextureId,
};

struct Page {
    ctx: Context,
    time: f64,
    head: PrimaryHeader,
    catalog: Pages,
    options: Options,
    origin: f32,
    thumb: Option<Rect>,
    back: bool,
    rtl: bool,
    host: Rect,
}

impl Page {
    fn new(page: usize, glass: bool) -> Self {
        let mut scene = Self {
            ctx: Context::default(),
            time: 0.,
            head: PrimaryHeader {
                page,
                sub: 0,
                enabled: true,
                wide: false,
                glass,
                blur: true,
                primary_title_alpha: 1.,
                center_obstruction_start: None,
                inset: 8.,
                bottom: 76.,
            },
            catalog: Pages::default(),
            options: Options::default(),
            origin: 0.,
            thumb: None,
            back: false,
            rtl: false,
            host: Rect::from_min_size(pos2(32., 20.), vec2(420., 800.)),
        };
        scene.catalog.icon_options(glass, true);
        scene.frame(0., vec![]);
        scene.frame(0.02, vec![]);
        scene
    }

    fn frame(&mut self, dt: f64, events: Vec<Event>) -> FullOutput {
        self.time += dt;
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_max(
                Pos2::ZERO,
                self.host.max + vec2(20., 20.),
            )),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        self.ctx.run(raw, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let mut panel = ui.new_child(UiBuilder::new().max_rect(self.host).layout(
                    egui::Layout::top_down(if self.rtl {
                        egui::Align::Max
                    } else {
                        egui::Align::Min
                    }),
                ));
                panel.shrink_clip_rect(self.host);
                panel.spacing_mut().item_spacing = Vec2::ZERO;
                let head = self.head;
                let scroll = panel.make_persistent_id(Id::new(("content", head.page, head.sub)));
                // OverscrollArea keeps the translated list in its own child
                // Ui while the thumb remains on this stationary panel.
                let scroll = if head.page == 0 && head.sub == 0 {
                    let area = scroll.with(("overscroll", false));
                    panel
                        .make_persistent_id(Id::new(area.with("list")))
                        .with(Id::new(area))
                } else {
                    scroll
                };
                self.back = head.show(
                    &mut panel,
                    &mut self.catalog,
                    &mut self.options,
                    |content, catalog| {
                        self.origin = content.cursor().top();
                        if head.page == 1 {
                            catalog.show(content, 1);
                        } else {
                            content.add_space(2500.);
                        }
                    },
                );
                self.thumb = ctx
                    .read_response(scroll.with("miuix-thumb"))
                    .map(|r| r.rect);
            });
        })
    }

    fn scroll(&mut self, dy: f32) -> FullOutput {
        self.frame(
            0.01,
            vec![
                Event::PointerMoved(self.host.center()),
                Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta: vec2(0., dy),
                    modifiers: Modifiers::NONE,
                },
            ],
        );
        self.frame(0.016, vec![])
    }

    fn click(&mut self, pos: Pos2) {
        self.frame(0.02, vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.frame(
                0.02,
                vec![Event::PointerButton {
                    pos,
                    pressed,
                    button: PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                }],
            );
        }
    }
}

fn text(output: &FullOutput, label: &str) -> Option<Pos2> {
    output.shapes.iter().find_map(|s| match &s.shape {
        Shape::Text(t) if t.galley.text() == label => {
            let p = s.shape.visual_bounding_rect().center();
            s.clip_rect.contains(p).then_some(p)
        }
        _ => None,
    })
}

fn contains_texture(output: &FullOutput, needle: TextureId) -> bool {
    fn uses(shape: &Shape, needle: TextureId) -> bool {
        match shape {
            Shape::Mesh(m) => m.texture_id == needle,
            Shape::Vec(shapes) => shapes.iter().any(|s| uses(s, needle)),
            _ => false,
        }
    }
    output.shapes.iter().any(|s| uses(&s.shape, needle))
}

#[cfg(target_os = "windows")]
#[test]
fn home_defers_glass_title_padding_but_keeps_the_current_wheel_tick() {
    for glass in [false, true] {
        let mut page = Page::new(0, glass);
        let expanded = page.origin;
        page.frame(
            0.01,
            vec![
                Event::PointerMoved(page.host.center()),
                Event::MouseWheel {
                    unit: MouseWheelUnit::Line,
                    delta: vec2(0., -1.),
                    modifiers: Modifiers::NONE,
                },
            ],
        );
        // The 6 dp impulse is followed by 10 ms at 1 dp/ms. Glass still
        // displays the previously measured padding on this layout.
        page.frame(0.010, vec![]);
        let expected = if glass { 6. } else { 16. };
        assert!(
            (expanded - page.origin - expected).abs() < 0.1,
            "glass {glass}, shift {}",
            expanded - page.origin
        );
        // A fresh layout at the same time exposes the pending measurement.
        page.frame(0., vec![]);
        assert!((expanded - page.origin - 16.).abs() < 0.1);
        let current = page.origin;
        page.frame(0., vec![]);
        assert_eq!(current, page.origin);
    }
}

#[test]
fn compact_title_scrolls_continuously_and_uses_page_specific_blur() {
    for glass in [false, true] {
        let mut page = Page::new(2, glass);
        let expanded = page.origin;
        assert!(expanded > page.host.top() + 64.);
        assert!((page.thumb.unwrap().top() - expanded).abs() < 1.);
        let start = page.frame(0.01, vec![]);
        let before = text(&start, "Color").unwrap();
        let partial = page.scroll(-6.);
        let after = text(&partial, "Color").unwrap();
        assert!((page.origin - expanded + 6.).abs() < 0.1);
        assert!(after.y < before.y);
        let texture = if glass {
            TextureId::User(u64::MAX - 3)
        } else {
            crate::gpu::NAV_BLUR
        };
        assert!(contains_texture(&partial, texture));
        if glass {
            assert!(!contains_texture(&start, texture));
            assert!(partial.shapes.iter().any(|s| {
                match &s.shape {
                    Shape::Callback(c) => c
                        .callback
                        .downcast_ref::<crate::effects::Preview>()
                        .is_some_and(|v| {
                            v.config.radius == 20.
                                && v.config.direction == 0
                                && v.config.curve == 1.
                        }),
                    _ => false,
                }
            }));
        }
        page.frame(0.06, vec![]);
        assert!((page.origin - expanded + 6.).abs() < 0.1);
        page.frame(0.2, vec![]);
        page.frame(0.35, vec![]);
        assert_eq!(page.origin, expanded);
        page.head.blur = false;
        let no_blur = page.scroll(-6.);
        assert!(!contains_texture(&no_blur, texture));
    }
}

#[test]
fn wide_header_is_pinned_and_insets_are_applied_exactly_once() {
    for glass in [false, true] {
        let mut page = Page::new(3, glass);
        page.head.wide = true;
        page.host.max.x += 560.;
        page.head.inset = 44.;
        let start = page.frame(0.02, vec![]);
        let title = text(&start, "Text Style").unwrap();
        // AdaptiveTopAppBar pins the normal row for either material. This
        // retains the same four-point lower padding as a collapsed phone bar.
        let first = page.host.top() + 44. + 52. + 4.;
        assert!((page.origin - first).abs() < 0.1);
        assert!((page.thumb.unwrap().top() - first).abs() < 1.);
        assert!((title.x - page.host.center().x).abs() < 4.);
        // Let the compact title's independent alignment spring finish before
        // checking that scrolling leaves its pinned position unchanged.
        page.frame(1. / 60., vec![]);
        page.frame(1. / 60., vec![]);
        page.frame(1., vec![]);
        for _ in 0..8 {
            page.scroll(-6.);
        }
        let moved = page.frame(0.03, vec![]);
        assert!(page.origin < first - 40.);
        assert_eq!(text(&moved, "Text Style"), Some(title));
        page.scroll(-4000.);
        for _ in 0..18 {
            page.frame(0.05, vec![]);
        }
        assert!((page.thumb.unwrap().bottom() - page.host.bottom() + page.head.bottom).abs() < 1.);
    }
}

#[test]
fn a_classic_detail_title_respects_the_center_capsule_after_resizing() {
    let mut page = Page::new(4, false);
    page.ctx.style_mut(|s| s.animation_time = 0.);
    page.head.wide = true;
    page.head.sub = 1;
    page.host.max.x += 500.;
    let back = page.host.min + vec2(36., page.head.inset + 26.);
    let centered = page.frame(0.01, vec![]);
    let first = text(&centered, "Theme Settings").unwrap();
    assert!((first.x - page.host.center().x).abs() < 1.);
    let origin = page.origin;
    page.head.center_obstruction_start = Some(300.);
    let pushed = page.frame(0.01, vec![]);
    let left = text(&pushed, "Theme Settings").unwrap();
    assert!(left.x > back.x + 20. && left.x < page.host.left() + 300.);
    assert_eq!(page.origin, origin);
    page.head.center_obstruction_start = None;
    let restored = page.frame(0.01, vec![]);
    assert_eq!(text(&restored, "Theme Settings"), Some(first));
    page.click(back);
    assert!(page.back);
}

#[test]
fn collapsed_rail_hides_primary_titles_but_preserves_secondary_title_and_back() {
    let mut page = Page::new(4, true);
    page.head.wide = true;
    page.host.max.x += 420.;
    page.head.primary_title_alpha = 0.;
    page.head.center_obstruction_start = Some(280.);
    let primary = page.frame(0.02, vec![]);
    assert!(text(&primary, "Settings").is_none());
    assert!(text(&primary, page.head.subtitle()).is_none());
    page.head.sub = 1;
    let pushed = page.frame(0.02, vec![]);
    let title = text(&pushed, "Theme Settings").expect("visible leading title");
    let back = page.host.min + vec2(34., page.head.inset + 26.);
    assert!(title.x > back.x + 22.);
    assert!(title.x < page.host.left() + 280.);
    page.click(back);
    assert!(page.back);
    page.head.sub = 0;
    page.head.primary_title_alpha = 1.;
    page.ctx.style_mut(|s| s.animation_time = 0.);
    let restored = page.frame(0.02, vec![]);
    let title = text(&restored, "Settings").unwrap();
    assert!((title.x - page.host.center().x).abs() < 4.);
}

#[test]
fn settings_keeps_its_subtitle_when_collapsed_and_about_owns_its_entire_viewport() {
    for glass in [false, true] {
        let mut page = Page::new(4, glass);
        let version = page.head.subtitle();
        let initial = page.frame(0.02, vec![]);
        let top = page.origin;
        assert!(text(&initial, version).is_some());
        page.scroll(-150.);
        for _ in 0..24 {
            page.frame(0.04, vec![]);
        }
        let collapsed = page.frame(0.04, vec![]);
        assert!(text(&collapsed, version).unwrap().y < page.host.top() + 68.);
        page.head.sub = 1;
        let theme = page.frame(0.02, vec![]);
        assert!(page.origin < top - 12.);
        assert!(text(&theme, "Theme Settings").is_some());
        assert!(text(&theme, version).is_none());
        page.head.sub = 2;
        page.frame(0.02, vec![]);
        assert_eq!(page.origin, page.host.top());
        page.click(page.host.min + vec2(34., page.head.inset + 28.));
        assert!(page.back);
    }
}

#[test]
fn about_back_moves_its_hit_target_and_flips_the_arrow_in_rtl() {
    for glass in [false, true] {
        let mut page = Page::new(4, glass);
        page.rtl = true;
        page.head.sub = 2;
        let out = page.frame(0.02, vec![]);
        let edge = if glass { 34. } else { 36. };
        let y = page.host.top() + page.head.inset + 26.;
        let center = pos2(page.host.right() - edge, y);
        assert!(out.shapes.iter().any(|s| matches!(&s.shape, Shape::Mesh(m)
            if m.texture_id != TextureId::default() && m.calc_bounds().contains(center)
                && m.vertices[0].uv.x > m.vertices[1].uv.x)));
        page.click(pos2(page.host.left() + edge, y));
        assert!(!page.back);
        page.click(center);
        assert!(page.back);
    }
}

#[test]
fn tune_is_left_of_more_and_both_menu_anchors_survive_scrolling() {
    for glass in [false, true] {
        for more in [false, true] {
            let mut page = Page::new(0, glass);
            page.ctx.style_mut(|s| s.animation_time = 0.);
            page.scroll(-170.);
            for _ in 0..10 {
                page.frame(0.05, vec![]);
            }
            let edge = if glass { 34. } else { 36. };
            let gap = if glass { 52. } else { 48. };
            let x = page.host.right() - edge - if more { 0. } else { gap };
            page.click(pos2(x, page.host.top() + page.head.inset + 26.));
            page.frame(0.02, vec![]);
            let output = page.frame(0.02, vec![]);
            let label = if more {
                "Selection 1"
            } else {
                "Sort by capture date"
            };
            assert!(text(&output, label).is_some(), "{glass} {label}");
        }
    }
}

#[test]
fn home_pulls_below_the_title_and_rebounds_without_moving_the_track() {
    for glass in [true, false] {
        let mut page = Page::new(0, glass);
        let top = page.origin;
        let track = page.thumb.unwrap();
        let at = page.host.center();
        let end = at + vec2(0., 100.);
        let contact = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        page.scroll(5.);
        assert_eq!(page.origin, top);
        page.frame(0.02, vec![Event::PointerMoved(at), contact(at, true)]);
        page.frame(0.02, vec![Event::PointerMoved(end)]);
        let held = page.origin;
        assert!(held > top && held < top + 100.);
        assert_eq!(page.thumb, Some(track));
        page.frame(0.08, vec![contact(end, false)]);
        page.frame(0.016, vec![]);
        assert!((top..held).contains(&page.origin));
        for _ in 0..60 {
            page.frame(0.016, vec![]);
        }
        assert_eq!(page.origin, top);
        assert_eq!(page.thumb, Some(track));
        assert!(miuix::take_haptic_events(&page.ctx).is_empty());
        assert!(!page.ctx.has_requested_repaint());
    }
}

#[test]
fn hidden_bar_reserves_only_host_inset_and_does_not_draw_actions() {
    let mut page = Page::new(0, true);
    page.head.enabled = false;
    page.head.inset = 44.;
    let output = page.frame(0.01, vec![]);
    assert_eq!(page.origin, page.host.top() + 44.);
    assert!(text(&output, "Home").is_none());
    assert!((page.thumb.unwrap().top() - page.origin).abs() < 1.);
}

#[test]
fn glass_search_shrinks_and_fades_the_header_then_restores_it() {
    let mut page = Page::new(1, true);
    let output = page.frame(0.02, vec![]);
    let original = text(&output, "Icon").unwrap();
    let button = pos2(
        page.host.right() - 34.,
        page.host.top() + page.head.inset + 26.,
    );
    page.click(button);
    page.frame(0.02, vec![]);
    let entering = page.frame(0.065, vec![]);
    let (alpha, scale, blur) = page.catalog.icon_header_transition(&page.ctx);
    assert!(alpha > 0. && alpha < 1. && scale < 1. && blur > 0.);
    let reduced = text(&entering, "Icon").unwrap();
    assert!(reduced.x > original.x);
    let fully_open = page.frame(0.5, vec![]);
    assert!(text(&fully_open, "Icon").is_none());
    page.catalog.toggle_search();
    page.frame(0.01, vec![]);
    let restored = page.frame(0.5, vec![]);
    assert_eq!(text(&restored, "Icon"), Some(original));
}

#[test]
fn classic_search_and_its_track_follow_the_measured_header() {
    for wide in [false, true] {
        let mut page = Page::new(1, false);
        page.head.wide = wide;
        page.head.inset = 44.;
        // Pointer hit testing in egui uses the previous pass's widget rects.
        page.frame(0.01, vec![]);
        page.frame(0.01, vec![]);
        let launcher = Id::new("icon.search.launch");
        let first = page.ctx.read_response(launcher).unwrap().rect;
        assert!(
            (first.top() - page.origin).abs() < 1.,
            "wide={wide} launcher={first:?}, origin={}, thumb={:?}",
            page.origin,
            page.thumb
        );
        assert!((first.bottom() - page.thumb.unwrap().top()).abs() < 1.);
        page.scroll(-240.);
        for _ in 0..20 {
            page.frame(0.04, vec![]);
        }
        let collapsed = page.ctx.read_response(launcher).unwrap().rect;
        assert_eq!(
            collapsed,
            page.ctx.read_response(launcher).unwrap().interact_rect
        );
        if wide {
            assert_eq!(first, collapsed);
        } else {
            assert!(collapsed.top() < first.top() - 20.);
            assert!(collapsed.height() < first.height() - 10.);
        }
        page.click(collapsed.center());
        page.frame(0.01, vec![]);
        page.frame(0.56, vec![]);
        page.frame(0.01, vec![]);
        let edit = Id::new("icon.search.pager").with("query");
        let field = page
            .ctx
            .read_response(edit)
            .expect("search opens from its painted capsule");
        assert!(page.host.contains_rect(field.rect));
    }
}

#[test]
fn five_lists_keep_distinct_offsets_across_compact_and_wide_layouts() {
    let mut page = Page::new(0, true);
    page.ctx.style_mut(|s| s.animation_time = 0.);
    page.head.wide = true;
    page.host.max.x += 560.;
    let mut origins = [0.; 5];
    for (index, origin) in origins.iter_mut().enumerate() {
        page.head.page = index;
        page.frame(0.02, vec![]);
        let top = page.origin;
        for _ in 0..=index {
            page.scroll(-6.);
        }
        *origin = page.origin;
        assert!((top - *origin - 6. * (index + 1) as f32).abs() < 0.5);
    }
    // AppContent moves the pager between scaffolds. Hidden pages only
    // remeasure their title and body when they become visible again.
    for wide in [false, true] {
        page.head.wide = wide;
        page.host.max.x = page.host.left() + if wide { 980. } else { 420. };
        for (index, origin) in origins.iter().enumerate() {
            page.head.page = index;
            page.frame(0.02, vec![]);
            assert!(
                (page.origin - origin).abs() < 0.5,
                "page={index}, wide={wide}"
            );
        }
    }
}

#[test]
fn each_tab_keeps_its_scroll_position_and_back_stays_above_the_list() {
    for glass in [true, false] {
        let mut page = Page::new(0, glass);
        let top = page.origin;
        page.scroll(-350.);
        for _ in 0..24 {
            page.frame(0.04, vec![]);
        }
        let scrolled = page.origin;
        assert!(scrolled < page.host.top());
        page.head.page = 2;
        page.frame(0.02, vec![]);
        assert_eq!(page.origin, top);
        page.head.page = 0;
        page.frame(0.02, vec![]);
        assert!((page.origin - scrolled).abs() < 0.5);
        page.head.page = 4;
        page.head.sub = 1;
        page.frame(0.02, vec![]);
        page.scroll(-220.);
        for _ in 0..12 {
            page.frame(0.04, vec![]);
        }
        page.click(page.host.min + vec2(34., page.head.inset + 26.));
        assert!(page.back);
    }
}
