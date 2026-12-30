// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{CentralPanel, Context, Event, Frame, Modifiers, PointerButton, Pos2, RawInput};

const PATH: [&str; 7] = [
    "Internal storage",
    "DataBackup",
    "apps",
    "archive",
    "projects",
    "spring",
    "notes",
];

struct Sample {
    ctx: Context,
    state: BreadcrumbBarState,
    width: f32,
    count: usize,
    enabled: bool,
    indication: Option<bool>,
    style: Option<crate::MiuixIndication>,
    highlight: Option<i32>,
    rtl: bool,
    time: f64,
}

impl Default for Sample {
    fn default() -> Self {
        Self {
            ctx: Context::default(),
            state: BreadcrumbBarState::default(),
            width: 245.,
            count: PATH.len(),
            enabled: true,
            indication: None,
            style: None,
            highlight: None,
            rtl: false,
            time: 0.,
        }
    }
}

struct Pass {
    outer: Response,
    items: Vec<Response>,
    request: Option<usize>,
    shapes: Vec<egui::epaint::ClippedShape>,
}

impl Sample {
    fn frame(&mut self, events: Vec<Event>) -> Pass {
        self.time += 1. / 60.;
        let mut outer = None;
        let mut items = Vec::new();
        let mut request = None;
        let output = self.ctx.run(
            RawInput {
                time: Some(self.time),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(self.width, 100.))),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let layout = if self.rtl {
                        Layout::right_to_left(Align::Min)
                    } else {
                        Layout::left_to_right(Align::Min)
                    };
                    ui.with_layout(layout, |ui| {
                        let id = ui.make_persistent_id(Id::new("path")).with("breadcrumb");
                        let mut bar = BreadcrumbBar::new(&PATH[..self.count], &mut request)
                            .enabled(self.enabled)
                            .indication_style(self.style)
                            .list_state(&mut self.state)
                            .id_salt("path");
                        if let Some(visible) = self.indication {
                            bar = bar.indication(visible);
                        }
                        if let Some(i) = self.highlight {
                            bar = bar.highlight_index(i);
                        }
                        outer = Some(ui.add(bar));
                        items = (0..self.count)
                            .map(|i| ctx.read_response(id.with(i)).unwrap())
                            .collect();
                    });
                });
            },
        );
        Pass {
            outer: outer.unwrap(),
            items,
            request,
            shapes: output.shapes,
        }
    }
    fn click(&mut self, pos: Pos2) -> Pass {
        self.frame(vec![Event::PointerMoved(pos), button(pos, true)]);
        self.frame(vec![button(pos, false)])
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
fn key(key: Key) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}
fn near(a: f32, b: f32) {
    assert!((a - b).abs() < 0.6, "expected {a} near {b}");
}

#[test]
fn segment_tint_can_be_hidden_disabled_or_reset_without_changing_the_request() {
    let style = crate::MiuixIndication {
        color: Color32::RED,
        hover_alpha: 0.125,
        press_alpha: 0.5,
        focus_alpha: 0.,
    };
    let mut bar = Sample {
        count: 2,
        width: 480.,
        style: Some(style),
        ..Default::default()
    };
    bar.ctx.style_mut(|s| s.animation_time = 0.);
    let pos = bar.frame(vec![]).items[0].rect.center();
    let tints = |pass: &Pass, alpha| {
        let ink = style.color.gamma_multiply(alpha);
        pass.shapes
            .iter()
            .filter(|s| matches!(&s.shape, Shape::Rect(r) if r.fill == ink))
            .count()
    };
    assert_eq!(tints(&bar.frame(vec![Event::PointerMoved(pos)]), 0.125), 1);
    let down = bar.frame(vec![button(pos, true)]);
    assert_eq!(tints(&down, 0.625), 1);
    let tint = style.color.gamma_multiply(0.625);
    let label = down
        .shapes
        .iter()
        .position(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == PATH[0]))
        .unwrap();
    assert!(
        down.shapes[..label]
            .iter()
            .any(|s| matches!(&s.shape, Shape::Rect(r) if r.fill == tint))
    );
    let up = bar.frame(vec![button(pos, false)]);
    assert_eq!(up.request, Some(0));
    assert_eq!(tints(&up, 0.625), 1);
    bar.indication = Some(false);
    assert_eq!(tints(&bar.frame(vec![]), 0.625), 0);
    bar.indication = Some(true);
    bar.enabled = false;
    assert_eq!(tints(&bar.frame(vec![]), 0.625), 0);
    bar.enabled = true;
    bar.style = None;
    assert_eq!(tints(&bar.frame(vec![]), 0.125), 0);
}

#[test]
fn row_fills_available_width_including_empty_and_preserves_all_segments() {
    let mut bar = Sample {
        count: 0,
        ..Default::default()
    };
    let pass = bar.frame(vec![]);
    assert_eq!(pass.outer.rect.size(), vec2(bar.width, 48.));
    assert!(pass.items.is_empty());
    bar.count = PATH.len();
    let pass = bar.frame(vec![]);
    assert_eq!(pass.outer.rect.size(), vec2(bar.width, 48.));
    let last = pass.items.last().unwrap();
    near(last.rect.right(), bar.width - 12.);
    assert_eq!(last.rect.height(), 32.);
    assert_eq!(last.rect.top(), 8.);
    near(last.rect.left() - pass.items[5].rect.right(), 18.);
    assert!(pass.items[0].rect.right() < 0.);
    near(bar.state.offset(), bar.state.max_offset());
    let pass = bar.click(last.rect.center());
    assert_eq!(pass.request, Some(PATH.len() - 1));
    assert!(pass.outer.clicked());
    assert!(bar.frame(vec![]).request.is_none());
}

#[test]
fn cancelled_segment_drops_the_synthesized_release_and_accepts_a_fresh_tap() {
    let mut bar = Sample::default();
    let pos = bar.frame(vec![]).items.last().unwrap().rect.center();
    bar.frame(vec![Event::PointerMoved(pos), button(pos, true)]);
    bar.frame(vec![Event::Touch {
        device_id: egui::TouchDeviceId(1),
        id: egui::TouchId(1),
        phase: egui::TouchPhase::Cancel,
        pos,
        force: None,
    }]);
    let up = bar.frame(vec![button(pos, false)]);
    assert!(!up.outer.clicked());
    assert_eq!(up.request, None);
    assert_eq!(bar.click(pos).request, Some(PATH.len() - 1));
}

#[test]
fn initial_and_animated_center_include_the_trailing_separator() {
    let mut bar = Sample {
        highlight: Some(2),
        ..Default::default()
    };
    let pass = bar.frame(vec![]);
    near(pass.items[2].rect.center().x + 9., bar.width / 2.);
    let old = bar.state.offset();
    bar.highlight = Some(3);
    bar.frame(vec![]);
    near(bar.state.offset(), old);
    bar.frame(vec![]);
    let middle = bar.state.offset();
    assert!(middle > old);
    bar.time += 1.;
    let pass = bar.frame(vec![]);
    assert!(bar.state.offset() > middle);
    near(pass.items[3].rect.center().x + 9., bar.width / 2.);
    let clicked = bar.click(pass.items[2].rect.center());
    assert_eq!(clicked.request, Some(2));
    near(clicked.items[3].rect.center().x + 9., bar.width / 2.);
}

#[test]
fn invalid_highlights_skip_centering_and_explicit_scroll_survives_recreation() {
    let mut bar = Sample {
        highlight: Some(-1),
        ..Default::default()
    };
    let first = bar.frame(vec![]);
    near(first.items[0].rect.left(), 12.);
    bar.state.scroll_to(120.);
    bar.ctx = Context::default();
    bar.highlight = Some(100);
    bar.frame(vec![]);
    near(bar.state.offset(), 120.);
    bar.highlight = Some(2);
    let pass = bar.frame(vec![]);
    near(pass.items[2].rect.center().x + 9., bar.width / 2.);
    bar.state.scroll_to(0.);
    bar.frame(vec![]);
    near(bar.state.offset(), 0.);
    bar.count -= 1;
    let pass = bar.frame(vec![]);
    near(pass.items[2].rect.center().x + 9., bar.width / 2.);
}

#[test]
fn disabled_buttons_still_allow_drag_and_keep_vertical_wheel_for_parent() {
    let mut bar = Sample {
        enabled: false,
        highlight: Some(-1),
        ..Default::default()
    };
    let first = bar.frame(vec![]);
    let pos = first.items[0].rect.center();
    assert!(!first.items[0].enabled());
    assert_eq!(first.items[0].sense, Sense::hover());
    assert_eq!(bar.click(pos).request, None);
    bar.frame(vec![
        Event::PointerMoved(pos),
        Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0., -6.),
            modifiers: Modifiers::NONE,
        },
    ]);
    near(bar.state.offset(), 0.);
    assert!(bar.ctx.input(|i| i.smooth_scroll_delta.y < 0.));
    bar.frame(vec![button(pos, true)]);
    let dest = pos - vec2(52., 0.);
    bar.frame(vec![Event::PointerMoved(dest)]);
    let up = bar.frame(vec![button(dest, false)]);
    assert!(bar.state.offset() > 40.);
    assert_eq!(up.request, None);
    assert!(!up.outer.clicked());
}

#[test]
fn rtl_mirrors_geometry_separator_uv_and_keyboard_navigation() {
    let mut ltr = Sample {
        highlight: Some(2),
        ..Default::default()
    };
    let mut rtl = Sample {
        rtl: true,
        highlight: Some(2),
        ..Default::default()
    };
    let a = ltr.frame(vec![]);
    let b = rtl.frame(vec![]);
    for (left, right) in a.items.iter().zip(&b.items) {
        near(left.rect.left() + right.rect.right(), ltr.width);
    }
    let uv = |frame: &Pass| {
        frame
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Mesh(mesh) if mesh.vertices.len() == 4 => Some(mesh.vertices[0].uv.x),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(uv(&a), 0.);
    assert_eq!(uv(&b), 1.);
    b.items[2].request_focus();
    let pass = rtl.frame(vec![key(Key::ArrowLeft)]);
    assert!(
        pass.items[3].has_focus(),
        "focus {:?}",
        pass.items.iter().position(Response::has_focus)
    );
    near(pass.items[3].rect.center().x - 9., rtl.width * 0.5);
    assert_eq!(rtl.frame(vec![key(Key::Enter)]).request, Some(3));
    let pass = rtl.frame(vec![key(Key::ArrowRight)]);
    assert!(pass.items[2].has_focus());
    assert_eq!(rtl.frame(vec![key(Key::Space)]).request, Some(2));
}

#[test]
fn home_and_end_reveal_offscreen_segments_without_changing_highlight() {
    let mut bar = Sample::default();
    let pass = bar.frame(vec![]);
    pass.items.last().unwrap().request_focus();
    let start = bar.frame(vec![key(Key::Home)]);
    assert!(start.items[0].has_focus());
    near(start.items[0].rect.left(), 12.);
    assert_eq!(start.request, None);
    let next = bar.frame(vec![key(Key::ArrowRight)]);
    assert!(
        next.items[1].has_focus(),
        "focus {:?}",
        next.items.iter().position(Response::has_focus)
    );
    let end = bar.frame(vec![key(Key::End)]);
    assert!(end.items.last().unwrap().has_focus());
    near(end.items.last().unwrap().rect.right(), bar.width - 12.);
    assert_eq!(bar.frame(vec![key(Key::Enter)]).request, Some(6));
}

#[test]
fn partially_visible_segments_clip_hits_and_wheel_is_consumed_only_in_range() {
    let mut bar = Sample {
        highlight: Some(-1),
        ..Default::default()
    };
    bar.state.scroll_to(35.);
    let first = bar.frame(vec![]);
    let item = &first.items[0];
    assert!(item.rect.left() < 0.);
    near(item.interact_rect.left(), 12.);
    assert_eq!(bar.click(pos2(3., 24.)).request, None);
    near(bar.state.offset(), 35.);
    let inside = item.interact_rect.center();
    bar.frame(vec![Event::PointerMoved(inside), button(inside, true)]);
    near(bar.state.offset(), 35.);
    assert_eq!(bar.frame(vec![button(inside, false)]).request, Some(0));
    near(bar.state.offset(), 35.);
    let wheel = |delta| {
        vec![
            Event::PointerMoved(pos2(40., 24.)),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(delta, 0.),
                modifiers: Modifiers::NONE,
            },
        ]
    };
    bar.frame(wheel(-4.));
    assert!(
        bar.state.offset() > 35.,
        "{:?} {:?}",
        bar.state,
        bar.ctx
            .input(|i| (i.smooth_scroll_delta, i.raw_scroll_delta))
    );
    near(bar.ctx.input(|i| i.smooth_scroll_delta.x), 0.);
    bar.state.scroll_to(0.);
    bar.frame(wheel(4.));
    assert!(bar.ctx.input(|i| i.smooth_scroll_delta.x > 0.));
}

#[test]
fn tab_reaches_a_real_segment_and_single_item_can_be_activated() {
    let mut bar = Sample::default();
    bar.frame(vec![]);
    let tab = bar.frame(vec![key(Key::Tab)]);
    let focused = tab.items.iter().position(Response::has_focus).unwrap();
    assert_eq!(bar.frame(vec![key(Key::Enter)]).request, Some(focused));
    bar.count = 1;
    let pass = bar.frame(vec![]);
    near(bar.state.max_offset(), 0.);
    assert_eq!(bar.click(pass.items[0].rect.center()).request, Some(0));
}

#[test]
fn another_highlight_interrupts_an_animation_without_late_recentering() {
    let mut bar = Sample {
        highlight: Some(2),
        ..Default::default()
    };
    bar.frame(vec![]);
    let initial = bar.state.offset();
    bar.highlight = Some(3);
    bar.frame(vec![]);
    bar.frame(vec![]);
    assert!(bar.state.offset() > initial);
    bar.highlight = Some(2);
    bar.frame(vec![]);
    near(bar.state.offset(), initial);
    bar.time += 1.;
    bar.frame(vec![]);
    near(bar.state.offset(), initial);
    bar.highlight = Some(6);
    let end = bar.frame(vec![]);
    near(end.items.last().unwrap().rect.right(), bar.width - 12.);
}

#[test]
fn explicit_scroll_stops_inertia_after_release() {
    let mut bar = Sample {
        highlight: Some(0),
        ..Default::default()
    };
    let first = bar.frame(vec![]);
    let pos = first.items[0].rect.center();
    bar.frame(vec![Event::PointerMoved(pos), button(pos, true)]);
    for step in 1..=3 {
        bar.frame(vec![Event::PointerMoved(pos - vec2(12. * step as f32, 0.))]);
    }
    bar.frame(vec![button(pos - vec2(36., 0.), false)]);
    bar.state.scroll_to(111.);
    bar.frame(vec![]);
    near(bar.state.offset(), 111.);
    bar.frame(vec![]);
    near(bar.state.offset(), 111.);
}

#[test]
fn repeated_rows_share_segments_across_viewport_changes_and_drop_them_when_absent() {
    let ctx = Context::default();
    let draw = |width, clipped| {
        let mut rows = None;
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 120.))),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    if clipped {
                        ui.set_clip_rect(Rect::NOTHING);
                    }
                    rows = Some([true, false].map(|enabled| {
                        let id = ui.next_auto_id();
                        ui.add(BreadcrumbBar::new(&PATH, &mut None).enabled(enabled));
                        ui.memory_mut(|m| {
                            m.caches.cache::<Paths>().get(&id).unwrap().segments.clone()
                        })
                    }));
                });
            },
        );
        rows.unwrap()
    };
    let first = draw(245., false);
    assert_ne!(first[0][0].ink, first[1][0].ink);
    for (width, clipped) in [(300., true), (520., true), (210., false)] {
        let next = draw(width, clipped);
        for (before, after) in first.iter().zip(&next) {
            assert!(Arc::ptr_eq(before, after));
        }
    }
    let previous = Arc::downgrade(&first[0]);
    drop(first);
    let _ = ctx.run(Default::default(), |_| {});
    assert!(previous.upgrade().is_none());
}

#[test]
fn layout_rechecks_labels_style_and_atlas_without_relying_on_path_identity() {
    let ctx = crate::typography::test_metrics_context(false);
    let draw = |text: &str, highlight: usize, width: f32, ink| {
        let mut row = None;
        let _ = ctx.run(Default::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let path = [
                    BreadcrumbItem::new("raw").text(text),
                    BreadcrumbItem::new("dir"),
                ];
                let colors = BreadcrumbBarColors {
                    color: ink,
                    ..BreadcrumbBarColors::of(ui)
                };
                row = Some(
                    BreadcrumbBar::from_items(&path, &mut None)
                        .highlight_index(highlight)
                        .item_max_width(width)
                        .layout(ui, true, colors),
                );
            });
        });
        row.unwrap()
    };
    let a = draw("A very long display label 1", 1, 60., Color32::RED);
    let text = "A very long display label 2";
    let b = draw(text, 1, 60., Color32::RED);
    assert!(a[0].label.elided && b[0].label.elided);
    assert_eq!(b[0].label.text(), text);
    let c = draw(text, 1, 60., Color32::BLUE);
    assert_eq!(c[0].ink, Color32::BLUE);
    let d = draw(text, 0, 60., Color32::BLUE);
    assert_eq!(d[0].style.font_weight, FontWeight::Medium);
    let e = draw(text, 0, 160., Color32::BLUE);
    assert!(e[0].width > d[0].width);
    crate::typography::set_platform_metrics(&ctx, true);
    let desktop = draw(text, 0, 160., Color32::BLUE);
    assert!(!Arc::ptr_eq(&desktop, &e));
    crate::typography::set_platform_metrics(&ctx, false);
    let before = draw(text, 0, 160., Color32::BLUE);
    ctx.set_fonts(egui::FontDefinitions::default());
    let after = draw(text, 0, 160., Color32::BLUE);
    assert!(!Arc::ptr_eq(&before, &after));
    assert!(Arc::ptr_eq(&after, &draw(text, 0, 160., Color32::BLUE)));
}

#[test]
fn custom_colors_width_caps_and_labels_keep_their_roles() {
    let ctx = Context::default();
    let path = [
        BreadcrumbItem::new("file").text("A very long storage label that requires truncation"),
        BreadcrumbItem::new("short"),
    ];
    let mut id = Id::NULL;
    let output = ctx.run(Default::default(), |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            let mut request = None;
            let ink = BreadcrumbBarColors {
                highlight_color: Color32::RED,
                highlight_background_color: Color32::BLUE,
                separator_color: Color32::GREEN,
                ..BreadcrumbBarColors::of(ui)
            };
            let bar = BreadcrumbBar::from_items(&path, &mut request)
                .id_salt("custom")
                .highlight_index(0)
                .colors(ink)
                .inside_margin(Margin::symmetric(18, 3))
                .item_max_width(72.);
            let layout = bar.layout(ui, true, ink);
            assert!(layout[0].label.elided);
            assert_eq!(layout[0].label.text(), path[0].label());
            assert_eq!(layout[0].style, TextStyles::default().body2.medium());
            assert_eq!(layout[1].style, TextStyles::default().body2);
            near(layout[1].width, layout[1].label.size().x + 20.);
            let outer = ui.add(bar);
            assert_eq!(outer.rect.height(), 38.);
            id = ui
                .make_persistent_id(Id::new("custom"))
                .with("breadcrumb")
                .with(0usize);
        });
    });
    let item = ctx.read_response(id).unwrap();
    assert_eq!(item.rect.min, pos2(18., 3.));
    assert!(item.rect.width() <= 72.);
    assert!(
        output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, Shape::Path(p) if p.fill == Color32::BLUE))
    );
    assert!(
        output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, Shape::Mesh(m) if m.vertices[0].color == Color32::GREEN))
    );
}

#[test]
fn breadcrumb_theme_uses_only_body_size_and_keeps_explicit_weights() {
    let ctx = Context::default();
    let _ = ctx.run(Default::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            let mut request = None;
            let bar = BreadcrumbBar::new(&["One\nTwo", "Three"], &mut request);
            let measure = |ui: &Ui| bar.layout(ui, true, BreadcrumbBarColors::of(ui));
            let default = measure(ui);
            assert_eq!(default[0].style, TextStyle::new(14.));
            assert_eq!(default[1].style, TextStyle::new(14.).medium());
            let styles = TextStyles {
                main: TextStyle::new(16.).bold().line_height(1.3),
                body2: TextStyle::new(20.).bold().line_height(2.),
                ..TextStyles::default()
            };
            styles.scope(ui, |ui| {
                let segments = measure(ui);
                let normal = TextStyle::new(20.).line_height(1.3);
                assert_eq!(segments[0].style, normal);
                assert_eq!(segments[1].style, normal.medium());
                assert!(segments[1].width > default[1].width);
                assert_eq!(segments[0].label.rows.len(), 1);
                assert!(segments[0].label.elided);
                assert_eq!(segments[0].label.rows[0].text(), "One…");
            });
            near(measure(ui)[1].width, default[1].width);
        });
    });
}

#[test]
fn breadcrumb_opacity_replaces_the_translucent_theme_alpha() {
    let dark = BreadcrumbBarColors::from(Colors::fixed(true));
    assert_eq!(dark.color, Color32::from_white_alpha(140));
    assert_eq!(dark.background_color, Color32::from_white_alpha(26));

    let mut custom = Colors::fixed(false);
    custom.primary = Color32::BLUE.gamma_multiply(0.5);
    let colors = BreadcrumbBarColors::from(custom);
    assert_eq!(
        colors.highlight_background_color,
        Color32::BLUE.gamma_multiply(0.2)
    );
    assert_eq!(colors.highlight_color, custom.primary);
}

#[test]
fn fixed_and_monet_selection_use_primary_and_container_roles() {
    for dark in [false, true] {
        let theme = Colors::fixed(dark);
        let ink = BreadcrumbBarColors::from(theme);
        assert_eq!(ink.highlight_color, theme.primary);
        assert_eq!(
            ink.highlight_background_color,
            theme.primary.gamma_multiply(0.2)
        );
        assert_eq!(
            ink.disabled_background_color,
            theme.disabled_secondary_variant
        );
        assert_eq!(ink.disabled_color, theme.disabled_on_secondary_variant);
        let dynamic = Colors::from_seed(
            Color32::BLUE,
            crate::ThemeColorSpec::Spec2021,
            crate::ThemePaletteStyle::TonalSpot,
            dark,
        );
        let ink = BreadcrumbBarColors::from(dynamic);
        assert_eq!(ink.highlight_color, dynamic.on_primary_container);
        assert_eq!(ink.highlight_background_color, dynamic.primary_container);
    }
}

#[test]
fn drag_through_enabled_segment_cancels_click_and_overscroll_rebounds() {
    let mut bar = Sample {
        highlight: Some(0),
        ..Default::default()
    };
    let first = bar.frame(vec![]);
    let pos = first.items[0].rect.center();
    bar.frame(vec![Event::PointerMoved(pos), button(pos, true)]);
    let dest = pos + vec2(70., 0.);
    bar.frame(vec![Event::PointerMoved(dest)]);
    let held = bar.frame(vec![]);
    let pull = held.items[0].rect.left() - 12.;
    assert!(pull > 0. && pull < 70., "pull {pull}");
    let reverse = dest - vec2(10., 0.);
    bar.frame(vec![Event::PointerMoved(reverse)]);
    let reduced = bar.frame(vec![]).items[0].rect.left() - 12.;
    assert!(reduced > 0. && reduced < pull);
    near(bar.state.offset(), 0.);
    let released = bar.frame(vec![button(reverse, false)]);
    assert_eq!(released.request, None);
    for _ in 0..60 {
        bar.frame(vec![]);
    }
    near(bar.frame(vec![]).items[0].rect.left(), 12.);
}

#[test]
fn disabled_does_not_take_keyboard_focus_and_reduced_motion_centers_immediately() {
    let mut bar = Sample {
        highlight: Some(2),
        ..Default::default()
    };
    bar.ctx.style_mut(|s| s.animation_time = 0.);
    let first = bar.frame(vec![]);
    first.items[2].request_focus();
    bar.enabled = false;
    bar.highlight = Some(3);
    let pass = bar.frame(vec![key(Key::Enter)]);
    assert_eq!(pass.request, None);
    assert!(
        pass.items
            .iter()
            .all(|hit| !hit.has_focus() && !hit.enabled())
    );
    near(pass.items[3].rect.center().x + 9., bar.width / 2.);
}

#[test]
fn joins_raw_paths_without_substituting_labels() {
    let items = [
        BreadcrumbItem::new("/storage/emulated/0").text("Internal storage"),
        BreadcrumbItem::new("DataBackup"),
    ];
    assert_eq!(items[0].label(), "Internal storage");
    assert_eq!(items[1].label(), "DataBackup");
    assert_eq!(join_to_path(&items, "/"), "/storage/emulated/0/DataBackup");
    assert_eq!(
        join_to_path(&items, "::"),
        "/storage/emulated/0::DataBackup"
    );
    assert_eq!(join_to_path(&[], "/"), "");
}
