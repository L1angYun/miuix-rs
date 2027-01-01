// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{Align, Color32, FullOutput, Layout, epaint::TextShape};

#[derive(Clone, Copy, Debug)]
enum Mode {
    Pills,
    Scroll,
    Segmented,
}

struct Tabs {
    ctx: Context,
    mode: Mode,
    width: f32,
    selected: usize,
    rtl: bool,
    animate: bool,
    enabled: bool,
    clip: Option<Rect>,
    dynamic: Option<bool>,
    slop: Option<f32>,
    changed: bool,
    clicked: bool,
    selections: Vec<usize>,
}

impl Tabs {
    fn new(mode: Mode, rtl: bool) -> Self {
        Self {
            ctx: Context::default(),
            mode,
            rtl,
            width: 360.,
            selected: 0,
            animate: false,
            enabled: true,
            clip: None,
            dynamic: None,
            slop: None,
            changed: false,
            clicked: false,
            selections: Vec::new(),
        }
    }

    fn run(&mut self, events: Vec<Event>) -> FullOutput {
        self.changed = false;
        self.clicked = false;
        self.selections.clear();
        frame(&self.ctx, events, |ui| {
            if self.animate {
                ui.style_mut().animation_time = 0.2;
            }
            let align = if self.rtl { Align::Max } else { Align::Min };
            ui.with_layout(Layout::top_down(align), |ui| {
                if !self.enabled {
                    ui.disable();
                }
                if let Some(clip) = self.clip {
                    ui.shrink_clip_rect(clip);
                }
                let mut tabs = GlassTabRow::new(&mut self.selected, &["One", "Two", "Three"])
                    .on_select(|index| self.selections.push(index))
                    .scrollable(matches!(self.mode, Mode::Scroll))
                    .width(self.width)
                    .shadow(false)
                    .stroke(false);
                if matches!(self.mode, Mode::Segmented) {
                    tabs = tabs.segmented(true);
                }
                if let Some(dynamic) = self.dynamic {
                    tabs = tabs.dynamic_color(dynamic);
                }
                if let Some(slop) = self.slop {
                    tabs = tabs.touch_slop(slop);
                }
                let response = ui.add(tabs);
                self.changed |= response.changed();
                self.clicked |= response.clicked();
            });
        })
    }

    fn down(&mut self, pos: Pos2) -> FullOutput {
        self.run(vec![Event::PointerMoved(pos), button(pos, true)])
    }

    fn up(&mut self, pos: Pos2) -> FullOutput {
        self.run(vec![button(pos, false)])
    }

    fn key(&mut self, key: Key) -> FullOutput {
        self.run(vec![key_event(key, true), key_event(key, false)])
    }
}

fn key_event(key: Key, pressed: bool) -> Event {
    Event::Key {
        key,
        pressed,
        repeat: false,
        physical_key: None,
        modifiers: Modifiers::NONE,
    }
}

fn text<'a>(frame: &'a FullOutput, label: &str) -> &'a TextShape {
    frame
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == label => Some(t),
            _ => None,
        })
        .unwrap_or_else(|| panic!("Missing label {label}"))
}

fn text_slot(frame: &FullOutput, label: &str) -> Rect {
    frame
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == label => Some(s.clip_rect),
            _ => None,
        })
        .unwrap_or_else(|| panic!("Missing label {label}"))
}

fn chip(frame: &FullOutput) -> Rect {
    frame
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Path(p) if (1..=68).contains(&p.fill.a()) => Some(Rect::from_points(&p.points)),
            _ => None,
        })
        .expect("Missing segmented indicator")
}

#[test]
fn controlled_activation_preserves_host_selection_and_reports_reselection_once() {
    for mode in [Mode::Pills, Mode::Scroll, Mode::Segmented] {
        let ctx = Context::default();
        let mut selected = 0;
        let mut draw = |events, accepted: Option<usize>, discard| {
            if let Some(page) = accepted {
                selected = page;
            }
            let mut reported = Vec::new();
            let mut flags = Vec::new();
            let out = frame(&ctx, events, |ui| {
                let mut tabs = GlassTabRow::new(&mut selected, &["A", "B"])
                    .colors(GlassTabColors {
                        selected_content_color: Some(Color32::RED),
                        content_color: Some(Color32::BLUE),
                        ..Default::default()
                    })
                    .controlled(true)
                    .on_select(|i| reported.push(i));
                tabs = match mode {
                    Mode::Pills => tabs,
                    Mode::Scroll => tabs.scrollable(true),
                    Mode::Segmented => tabs.segmented(true),
                };
                let hit = ui.add(tabs);
                flags.push((hit.clicked(), hit.changed()));
                if discard && ctx.current_pass_index() == 0 {
                    ctx.request_discard("Repeat controlled tabs");
                }
            });
            (out, selected, reported, flags)
        };
        let (initial, ..) = draw(vec![], None, false);
        for (label, index) in [("B", 1), ("A", 0)] {
            let p = text_slot(&initial, label).center();
            let (preview, ..) = draw(vec![Event::PointerMoved(p), button(p, true)], None, false);
            if matches!(mode, Mode::Segmented) {
                assert!(chip(&preview).contains(p));
            }
            let (released, selected, events, flags) = draw(vec![button(p, false)], None, true);
            assert_eq!(selected, 0, "{mode:?}");
            assert_eq!(events, [index], "{mode:?}");
            assert_eq!(flags, [(true, false); 2], "{mode:?}");
            assert_eq!(text(&released, "A").fallback_color, Color32::RED);
            assert_eq!(text(&released, "B").fallback_color, Color32::BLUE);
            if matches!(mode, Mode::Segmented) {
                assert_eq!(chip(&released), chip(&initial));
            }
        }
        if matches!(mode, Mode::Segmented) {
            let taps = ["A", "B", "A"]
                .into_iter()
                .flat_map(|label| {
                    let p = text_slot(&initial, label).center();
                    [button(p, true), button(p, false)]
                })
                .collect();
            let (out, selected, reports, flags) = draw(taps, None, true);
            assert_eq!((selected, reports), (0, vec![0, 1, 0]));
            assert_eq!(flags, [(true, false); 2]);
            assert_eq!(chip(&out), chip(&initial));
        }
        let (accepted, _, events, flags) = draw(vec![], Some(1), false);
        assert!(events.is_empty());
        assert_eq!(flags, [(false, false)]);
        assert_eq!(text(&accepted, "B").fallback_color, Color32::RED);
    }
}

fn fills(out: &FullOutput) -> Vec<Color32> {
    out.shapes
        .iter()
        .filter_map(|s| match &s.shape {
            Shape::Path(p) if p.fill.a() > 0 => Some(p.fill),
            _ => None,
        })
        .collect()
}

#[test]
fn custom_pill_tints_follow_the_actual_material_ramp_and_transition() {
    let rest = Color32::from_rgb(80, 45, 90);
    let body = Color32::from_rgba_unmultiplied(100, 30, 90, 160);
    let active = Color32::from_rgb(14, 110, 87);
    for scroll in [false, true] {
        let ctx = Context::default();
        let draw = |mut selected, backdrop, ramp, animate| {
            let out = frame(&ctx, vec![], |ui| {
                if animate {
                    ui.style_mut().animation_time = 0.2;
                }
                let mut row = GlassTabRow::new(&mut selected, &["A", "B"])
                    .colors(GlassTabColors {
                        selected_container_color: Some(active),
                        resting_container_color: Some(rest),
                        container_color: Some(body),
                        ..Default::default()
                    })
                    .scrollable(scroll)
                    .shadow(false)
                    .stroke(false)
                    .surface_alpha(ramp);
                if backdrop {
                    row = row.backdrop_texture(TextureId::User(122));
                }
                ui.add(row);
            });
            fills(&out)
        };
        assert_eq!(draw(0, false, 1., false), [active, rest]);
        assert_eq!(draw(0, true, 1., false), [active, body]);
        assert_eq!(
            draw(0, true, 0.5, false),
            [active, rest.gamma_multiply(0.5), body.gamma_multiply(0.5)]
        );
        // With no backdrop a settled unselected fill is hidden. Its outgoing
        // selected tint must still be drawn until the crossfade completes.
        draw(0, false, 0., true);
        let changing = draw(1, false, 0., true);
        assert_eq!(changing, [rest, active, body]);
        for _ in 0..12 {
            draw(1, false, 0., true);
        }
        assert_eq!(draw(1, false, 0., true), [rest, active]);
    }
}

#[test]
fn a_neutral_pill_accepts_a_custom_resting_rim_and_scales_its_mesh() {
    let ctx = Context::default();
    let draw = |strength| {
        let out = frame(&ctx, vec![], |ui| {
            ui.add(
                GlassTabRow::new(&mut 0, &["A", "B"])
                    .neutral(true)
                    .shadow(false)
                    .edge_stroke(None)
                    .colors(GlassTabColors {
                        resting_stroke_alpha: strength,
                        ..Default::default()
                    }),
            );
        });
        out.shapes.into_iter().find_map(|s| match s.shape {
            Shape::Mesh(m) => Some(m),
            _ => None,
        })
    };
    assert!(draw(None).is_none());
    assert!(draw(Some(f32::NAN)).is_none());
    let full = draw(Some(1.)).unwrap();
    let half = draw(Some(0.5)).unwrap();
    assert!(!full.vertices.is_empty());
    assert_eq!(full.indices, half.indices);
    assert!(
        full.vertices
            .iter()
            .zip(&half.vertices)
            .all(|(a, b)| a.pos == b.pos && a.color.gamma_multiply(0.5) == b.color)
    );
}

#[test]
fn custom_segment_indicator_uses_the_theme_exception_and_the_pressed_opacity_cap() {
    for dark in [false, true] {
        let normal = if dark {
            Color32::from_white_alpha(34)
        } else {
            Color32::from_black_alpha(15)
        };
        let held = if dark {
            Color32::from_white_alpha(66)
        } else {
            Color32::from_black_alpha(36)
        };
        let red = |a| Color32::from_rgba_premultiplied(a, 0, 0, a);
        for (indicator, pressed) in [(normal, held), (red(20), red(36)), (red(160), red(115))] {
            let ctx = Context::default();
            crate::Colors::fixed(dark).apply(&ctx);
            let draw = |events| {
                frame(&ctx, events, |ui| {
                    ui.add(
                        GlassTabRow::new(&mut 0, &["A", "B"])
                            .segmented(true)
                            .dynamic_color(false)
                            .track_color(Color32::TRANSPARENT)
                            .indicator_color(indicator)
                            .shadow(false),
                    );
                })
            };
            let initial = draw(vec![]);
            let p = text_slot(&initial, "A").center();
            assert_eq!(fills(&initial), [indicator]);
            assert_eq!(
                fills(&draw(vec![Event::PointerMoved(p), button(p, true)])),
                [pressed]
            );
            assert_eq!(fills(&draw(vec![button(p, false)])), [indicator]);
        }
    }
}

#[test]
fn temporary_tab_removal_never_commits_a_display_fallback() {
    for mode in [Mode::Pills, Mode::Scroll, Mode::Segmented] {
        let ctx = Context::default();
        let mut selected = 3;
        let mut run = |count, events| {
            let mut changed = false;
            frame(&ctx, events, |ui| {
                let labels = &["One", "Two", "Three", "Four"][..count];
                let tabs = GlassTabRow::new(&mut selected, labels);
                let tabs = match mode {
                    Mode::Pills => tabs,
                    Mode::Scroll => tabs.scrollable(true),
                    Mode::Segmented => tabs.segmented(true),
                };
                changed |= ui.add(tabs).changed();
            });
            (selected, changed)
        };
        for count in [4, 2, 0, 4, 2] {
            assert_eq!(run(count, vec![]), (3, false), "{mode:?}");
        }
        let x = if matches!(mode, Mode::Scroll) {
            110.
        } else {
            270.
        };
        let pos = pos2(x, 18.);
        run(2, vec![Event::PointerMoved(pos), button(pos, true)]);
        assert_eq!(
            run(
                2,
                vec![Event::Key {
                    key: Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }]
            ),
            (3, false)
        );
        assert_eq!(run(2, vec![button(pos, false)]), (3, false), "{mode:?}");
        assert_eq!(
            run(2, vec![Event::PointerMoved(pos), button(pos, true)]),
            (3, false)
        );
        assert_eq!(run(2, vec![button(pos, false)]), (1, true), "{mode:?}");
        assert_eq!(run(2, vec![]), (1, false));
    }
}

#[test]
fn plain_pills_only_select_clicks_and_scroll_drags_do_not_select() {
    let mut pills = Tabs::new(Mode::Pills, false);
    let start = pos2(50., 18.);
    let end = pos2(300., 18.);
    pills.run(vec![]);
    pills.down(start);
    pills.run(vec![Event::PointerMoved(end)]);
    pills.up(end);
    assert_eq!((pills.selected, pills.changed), (0, false));
    pills.down(end);
    pills.up(end);
    assert_eq!((pills.selected, pills.changed), (2, true));

    let mut scroll = Tabs::new(Mode::Scroll, false);
    scroll.width = 160.;
    // Also exercise a drag after the area has settled.
    scroll.run(vec![]);
    let initial = scroll.run(vec![]);
    let down = text(&initial, "Two").visual_bounding_rect().center();
    scroll.down(down);
    scroll.run(vec![Event::PointerMoved(down - vec2(28., 0.))]);
    scroll.run(vec![Event::PointerMoved(start)]);
    let released = scroll.up(start);
    assert_eq!((scroll.selected, scroll.changed), (0, false));
    assert!(text(&released, "Two").visual_bounding_rect().center().x < down.x - 20.);
}

#[test]
fn scroll_pills_accept_the_first_drag_and_drop_inertia_on_unmount() {
    for rtl in [false, true] {
        let mut row = Tabs::new(Mode::Scroll, rtl);
        row.width = 160.;
        let x = |out: &FullOutput| text(out, "Two").visual_bounding_rect().center().x;
        let start = pos2(x(&row.run(vec![])), 18.);
        let direction = if rtl { 1. } else { -1. };
        let end = start + vec2(direction * 78., 0.);
        row.down(start);
        row.run(vec![Event::PointerMoved(start + vec2(direction * 28., 0.))]);
        row.run(vec![Event::PointerMoved(end)]);
        let released = row.up(end);
        assert!((x(&released) - start.x) * direction > 20.);
        assert_eq!(row.selected, 0);
        assert_eq!(row.ctx.data(|d| d.count::<egui::scroll_area::State>()), 0);
        frame(&row.ctx, vec![], |_| {});
        let remounted = row.run(vec![]);
        assert_eq!(x(&remounted), start.x);
        assert_eq!(x(&row.run(vec![])), start.x);
    }
}

#[test]
fn changing_layout_during_a_held_scroll_does_not_revive_the_drag() {
    for rtl in [false, true] {
        for switch in [false, true] {
            let mut row = Tabs::new(Mode::Scroll, rtl);
            row.width = 160.;
            let x = |out: &FullOutput| text(out, "Two").visual_bounding_rect().center().x;
            let initial = x(&row.run(vec![]));
            let pos = |distance: f32| pos2(initial + if rtl { distance } else { -distance }, 18.);
            row.down(pos(0.));
            row.run(vec![Event::PointerMoved(pos(30.))]);
            let shifted = x(&row.run(vec![]));
            assert!((initial - shifted).abs() > 20.);
            if switch {
                row.mode = Mode::Pills;
            } else {
                row.enabled = false;
            }
            row.run(vec![]);
            row.mode = Mode::Scroll;
            row.enabled = true;
            let expected = if switch { initial } else { shifted };
            for distance in [40., 50., 60.] {
                assert_eq!(
                    x(&row.run(vec![Event::PointerMoved(pos(distance))])),
                    expected
                );
            }
            row.up(pos(60.));
            assert!(!row.clicked && row.selections.is_empty());
            assert_eq!(x(&row.run(vec![])), expected);
        }
    }
}

#[test]
fn disabling_during_a_press_discards_that_activation_only() {
    for mode in [Mode::Pills, Mode::Scroll, Mode::Segmented] {
        let mut tabs = Tabs::new(mode, false);
        let pos = text_slot(&tabs.run(vec![]), "Two").center();
        tabs.down(pos);
        tabs.enabled = false;
        tabs.run(vec![]);
        tabs.enabled = true;
        tabs.up(pos);
        assert_eq!(tabs.selected, 0, "{mode:?}");
        assert!(!tabs.clicked && !tabs.changed && tabs.selections.is_empty());
        tabs.down(pos);
        tabs.up(pos);
        assert_eq!(tabs.selected, 1, "{mode:?}");
        assert_eq!(tabs.selections, [1]);
    }
}

#[test]
fn releasing_on_a_pill_hidden_by_its_parent_does_not_click_it() {
    for mode in [Mode::Pills, Mode::Scroll] {
        let mut tabs = Tabs::new(mode, false);
        let pos = text_slot(&tabs.run(vec![]), "Two").center();
        tabs.down(pos);
        tabs.clip = Some(Rect::from_min_max(Pos2::ZERO, pos2(pos.x - 1., 60.)));
        tabs.up(pos);
        assert_eq!(tabs.selected, 0, "{mode:?}");
        assert!(!tabs.clicked && !tabs.changed && tabs.selections.is_empty());
    }
}

#[test]
fn a_row_scrolled_away_during_a_press_cannot_commit_on_reentry() {
    for mode in [Mode::Pills, Mode::Scroll, Mode::Segmented] {
        let mut tabs = Tabs::new(mode, false);
        let pos = text_slot(&tabs.run(vec![]), "Two").center();
        tabs.down(pos);
        tabs.clip = Some(Rect::from_min_max(pos2(0., 100.), pos2(360., 360.)));
        let hidden = tabs.run(vec![]);
        assert!(
            !hidden
                .shapes
                .iter()
                .any(|shape| matches!(&shape.shape, Shape::Text(_)))
        );
        tabs.clip = None;
        tabs.up(pos);
        assert_eq!(tabs.selected, 0, "{mode:?}");
        assert!(!tabs.clicked && !tabs.changed && tabs.selections.is_empty());
        tabs.run(vec![]);
        tabs.down(pos);
        tabs.up(pos);
        assert_eq!(tabs.selections, [1]);
    }
}

#[test]
fn culling_scroll_rows_preserves_layout_and_subsequent_auto_ids() {
    let ctx = Context::default();
    let draw = |clipped: bool| {
        let mut result = None;
        frame(&ctx, vec![], |ui| {
            let clip = ui.clip_rect();
            if clipped {
                ui.shrink_clip_rect(Rect::from_min_max(pos2(0., 240.), pos2(360., 360.)));
            }
            let row = ui.add(
                GlassTabRow::new(&mut 0, &["One", "Two", "Three"])
                    .width(150.)
                    .scrollable(true),
            );
            ui.set_clip_rect(clip);
            result = Some((row.rect, row.sense, ui.next_auto_id()));
        });
        result.unwrap()
    };
    assert_eq!(draw(false), draw(true));
}

#[test]
fn segmented_drag_uses_host_click_distance_unless_overridden() {
    for (slop, moved) in [(None, false), (Some(4.), true), (Some(f32::NAN), false)] {
        let mut tabs = Tabs::new(Mode::Segmented, false);
        tabs.ctx
            .options_mut(|o| o.input_options.max_click_dist = 15.);
        tabs.slop = slop;
        tabs.run(vec![]);
        let start = chip(&tabs.down(pos2(161., 20.)));
        let diff = chip(&tabs.run(vec![Event::PointerMoved(pos2(171., 20.))]));
        assert_eq!(diff.width() > start.width() + 20., moved);
        let past = chip(&tabs.run(vec![Event::PointerMoved(pos2(181., 20.))]));
        assert!(past.width() > start.width() + 20.);
    }
}

#[test]
fn rtl_paints_selects_and_moves_keyboard_focus_in_the_same_direction() {
    for mode in [Mode::Pills, Mode::Scroll, Mode::Segmented] {
        let mut tabs = Tabs::new(mode, true);
        let first = tabs.run(vec![]);
        let at = |label| text(&first, label).visual_bounding_rect().center();
        assert!(at("One").x > at("Two").x && at("Two").x > at("Three").x);
        tabs.down(at("Three"));
        tabs.up(at("Three"));
        assert_eq!((tabs.selected, tabs.changed), (2, true), "{mode:?}");
        let mut keyboard = Tabs::new(mode, true);
        keyboard.run(vec![]);
        keyboard.key(Key::Tab);
        keyboard.run(vec![]);
        keyboard.key(Key::ArrowLeft);
        assert_eq!(keyboard.selected, 1, "{mode:?}");
        keyboard.key(Key::ArrowRight);
        assert_eq!(keyboard.selected, 0, "{mode:?}");
    }
}

#[test]
fn segmented_drag_reenters_slop_in_both_directions_and_uses_the_up_delta() {
    for rtl in [false, true] {
        let pos = |x| pos2(if rtl { 360. - x } else { x }, 20.);
        let mut tabs = Tabs::new(Mode::Segmented, rtl);
        tabs.selected = 1;
        tabs.run(vec![]);
        let initial = chip(&tabs.down(pos(161.)));
        let before = chip(&tabs.run(vec![Event::PointerMoved(pos(163.))]));
        assert!((before.center().x - initial.center().x).abs() < 0.01);
        let outward = chip(&tabs.run(vec![Event::PointerMoved(pos(201.))]));
        let inward = chip(&tabs.run(vec![Event::PointerMoved(pos(163.))]));
        assert!((outward.center().x - inward.center().x).abs() > 20.);
        let leading = if rtl { inward.right() } else { inward.left() };
        let origin = if rtl { initial.right() } else { initial.left() };
        assert!(((leading - origin).abs() - 2.).abs() < 0.01, "{inward:?}");
        assert_eq!((tabs.selected, tabs.changed), (1, false));
        let settled = chip(&tabs.up(pos(316.)));
        assert_eq!((tabs.selected, tabs.changed), (2, true));
        assert!((settled.center().x - pos(301.).x).abs() < 1.);
    }
}

#[test]
fn vertical_jitter_is_not_cancellation_but_consumed_input_is() {
    let mut tabs = Tabs::new(Mode::Segmented, false);
    tabs.run(vec![]);
    let start = pos2(300., 15.);
    let end = pos2(300., 26.);
    tabs.down(start);
    tabs.run(vec![Event::PointerMoved(end)]);
    tabs.up(end);
    assert_eq!((tabs.selected, tabs.changed), (2, true));
    tabs.down(pos2(55., 15.));
    tabs.run(vec![Event::Touch {
        device_id: egui::TouchDeviceId(1),
        id: egui::TouchId(1),
        phase: egui::TouchPhase::Cancel,
        pos: pos2(55., 15.),
        force: None,
    }]);
    tabs.up(pos2(55., 15.));
    assert_eq!((tabs.selected, tabs.changed), (2, false));
}

#[test]
fn summary_is_a_color_role_and_segmented_dynamic_overrides_are_optional() {
    let mut scheme = crate::Colors::platform_dynamic(false);
    scheme.on_surface_variant_summary = Color32::from_rgba_unmultiplied(206, 63, 81, 170);
    for mode in [Mode::Pills, Mode::Scroll, Mode::Segmented] {
        let mut tabs = Tabs::new(mode, false);
        scheme.apply(&tabs.ctx);
        for dynamic in [None, Some(false), Some(true)] {
            tabs.dynamic = dynamic;
            let frame = tabs.run(vec![]);
            let selected = text(&frame, "One").fallback_color;
            let inactive = text(&frame, "Two").fallback_color;
            if matches!(mode, Mode::Segmented) {
                assert_eq!(
                    selected,
                    if dynamic == Some(false) {
                        scheme.on_surface
                    } else {
                        scheme.primary
                    }
                );
                assert_eq!(inactive, scheme.on_surface);
            } else {
                assert_eq!(inactive, scheme.on_surface_variant_summary);
                assert_eq!(selected, scheme.on_primary);
            }
        }
    }
}

#[test]
fn narrow_segmented_labels_keep_the_full_sixteen_point_inset() {
    let mut tabs = Tabs::new(Mode::Segmented, false);
    tabs.width = 142.;
    let out = tabs.run(vec![]);
    for name in ["One", "Two", "Three"] {
        let caption = text(&out, name);
        assert!((caption.galley.job.wrap.max_width - 8.).abs() < 0.01);
        assert!(caption.galley.elided);
    }
}

#[test]
fn desktop_tab_captions_center_ink_in_the_rounded_paragraph_box() {
    use crate::typography::{FontWeight, TextStyles, set_platform_metrics};

    for mode in [Mode::Pills, Mode::Segmented, Mode::Scroll] {
        for rtl in [false, true] {
            let mut tabs = Tabs::new(mode, rtl);
            // The bundled face leaves the centered galley inspectable, even
            // on Windows where MiSans normally paints a glyph mesh.
            let mut fonts = egui::FontDefinitions::default();
            let default = fonts.families[&egui::FontFamily::Proportional].clone();
            fonts.families.insert(FontWeight::Normal.family(), default);
            tabs.ctx.set_fonts(fonts);
            set_platform_metrics(&tabs.ctx, true);
            let mut widths = [0.; 3];
            let labels = ["One", "Two", "Three"];
            let _ = frame(&tabs.ctx, vec![], |ui| {
                let styles = TextStyles::of(ui);
                for (i, label) in labels.iter().enumerate() {
                    let style = if i == 0 {
                        styles.subtitle
                    } else {
                        styles.body2
                    };
                    widths[i] = style.single_line_width(ui, label).unwrap();
                }
            });
            // Changing the total by three pixels switches the parity of
            // every weighted slot. Scrollable slots keep their own width.
            for width in [360., 357.] {
                tabs.width = width;
                let out = tabs.run(vec![]);
                for (label, w) in labels.into_iter().zip(widths) {
                    let run = text(&out, label);
                    let slot = text_slot(&out, label);
                    assert!(!run.galley.elided);
                    assert_eq!(run.galley.job.halign, Align::Center);
                    let x = slot.left() + ((slot.width() - w) * 0.5).ceil() + w * 0.5;
                    assert!((run.pos.x - x).abs() < 0.001);
                    let bounds = run.galley.rect.translate(run.pos.to_vec2());
                    assert!((bounds.center().x - slot.center().x).abs() <= 1.);
                }
            }
            if !matches!(mode, Mode::Scroll) {
                tabs.width = 180.;
                let out = tabs.run(vec![]);
                let run = text(&out, "Three");
                assert!(run.galley.elided);
                assert_eq!(run.galley.job.halign, Align::Center);
                assert!((run.pos.x - text_slot(&out, "Three").center().x).abs() < 0.001);
            }
        }
    }
}

#[test]
fn scroll_measures_both_real_faces_and_keeps_neighbours_fixed() {
    use crate::typography::{FontWeight, TextStyles};
    use egui::{FontDefinitions, FontFamily};
    let mut fonts = FontDefinitions::default();
    let bold = FontWeight::Bold.family();
    fonts
        .families
        .insert(bold.clone(), fonts.families[&FontFamily::Monospace].clone());
    let ctx = Context::default();
    ctx.set_fonts(fonts);
    let labels = ["iiiiiiiiii", "Two"];
    let draw = |mut selected| {
        frame(&ctx, vec![], |ui| {
            ui.add(
                GlassTabRow::new(&mut selected, &labels)
                    .scrollable(true)
                    .min_tab_width(1.),
            );
        })
    };
    let inactive = draw(1);
    let active = draw(0);
    let a = &text(&active, labels[0]).galley;
    let b = &text(&inactive, labels[0]).galley;
    assert_eq!(a.job.sections[0].format.font_id.family, bold);
    assert_eq!(
        a.job.sections[0].format.font_id.size,
        TextStyles::default().subtitle.font_size
    );
    assert!(a.size().x > b.size().x && !a.elided);
    assert_eq!(a.job.wrap.max_width, b.job.wrap.max_width);
    assert!((a.job.wrap.max_width - a.size().x).abs() < 0.01);
    // Compare the allocated text slot. The ink bounds of the two faces
    // differ because of side bearings even when the slot is unchanged.
    assert_eq!(text_slot(&active, "Two"), text_slot(&inactive, "Two"));
}

#[test]
fn content_uses_the_navigation_tween_and_restarts_from_the_displayed_tint() {
    let mut tabs = Tabs::new(Mode::Pills, false);
    let mut colors = crate::Colors::fixed(false);
    colors.on_primary = Color32::from_rgb(10, 60, 237);
    colors.on_surface_variant_summary = Color32::from_rgb(243, 164, 43);
    colors.apply(&tabs.ctx);
    tabs.animate = true;
    let ink = |out: &FullOutput| text(out, "One").fallback_color;
    assert_eq!(ink(&tabs.run(vec![])), colors.on_primary);
    tabs.selected = 1;
    assert_eq!(ink(&tabs.run(vec![])), colors.on_primary);
    let start = tabs.ctx.input(|i| i.time);
    for _ in 0..3 {
        tabs.run(vec![]);
    }
    tabs.selected = 0;
    let mid = ink(&tabs.run(vec![]));
    let t = tabs.ctx.input(|i| (i.time - start) / 0.15);
    let expected = crate::nav::mix_oklab(
        colors.on_primary,
        colors.on_surface_variant_summary,
        crate::glass::nav_content(t as f32),
    );
    assert_eq!(mid, expected);
    assert_ne!(mid, colors.on_primary);
    for _ in 0..10 {
        tabs.run(vec![]);
    }
    assert_eq!(ink(&tabs.run(vec![])), colors.on_primary);
    tabs.selected = 1;
    tabs.run(vec![]);
    tabs.animate = false;
    assert_eq!(ink(&tabs.run(vec![])), colors.on_surface_variant_summary);
}

#[test]
fn pill_and_segment_tints_follow_the_label_through_reordering_and_rtl() {
    for mode in [Mode::Pills, Mode::Scroll, Mode::Segmented] {
        let ctx = Context::default();
        let draw = |labels: &[&str], mut selected, rtl| {
            frame(&ctx, vec![], |ui| {
                ui.style_mut().animation_time = 0.2;
                let align = if rtl { Align::Max } else { Align::Min };
                ui.with_layout(Layout::top_down(align), |ui| {
                    let tabs = GlassTabRow::new(&mut selected, labels).colors(GlassTabColors {
                        selected_content_color: Some(Color32::RED),
                        content_color: Some(Color32::BLUE),
                        ..Default::default()
                    });
                    ui.add(match mode {
                        Mode::Pills => tabs,
                        Mode::Scroll => tabs.scrollable(true),
                        Mode::Segmented => tabs.segmented(true),
                    });
                });
            })
        };
        let labels = ["A", "B", "C"];
        draw(&labels, 0, false);
        draw(&labels, 1, false);
        let start = ctx.input(|i| i.time);
        for (names, selected, rtl) in [
            (labels, 1, true),
            (["B", "C", "A"], 0, true),
            (["C", "A", "B"], 2, false),
        ] {
            let out = draw(&names, selected, rtl);
            let t = ctx.input(|i| ((i.time - start) / 0.15) as f32);
            let expected =
                crate::nav::mix_oklab(Color32::RED, Color32::BLUE, crate::glass::nav_content(t));
            assert_eq!(text(&out, "A").fallback_color, expected, "{mode:?}");
            assert_ne!(expected, Color32::BLUE);
        }
    }
}

#[test]
fn interrupting_a_segmented_press_restarts_a_full_navigation_tween() {
    let mut tabs = Tabs::new(Mode::Segmented, false);
    tabs.animate = true;
    tabs.dynamic = Some(false);
    let initial = tabs.run(vec![]);
    let pos = text_slot(&initial, "Two").center();
    let ink = text(&initial, "Two").fallback_color;
    let pressed = tabs.down(pos);
    assert_eq!(text(&pressed, "Two").fallback_color, ink);
    let start = tabs.ctx.input(|i| i.time);
    for _ in 0..3 {
        tabs.run(vec![]);
    }
    let released = tabs.up(pos);
    let end = tabs.ctx.input(|i| i.time);
    let amount = crate::glass::nav_content(((end - start) / 0.15) as f32);
    let faded = |a: f32| ink.gamma_multiply(1. - a * 0.4);
    assert_eq!(text(&released, "Two").fallback_color, faded(amount));
    for _ in 0..4 {
        let out = tabs.run(vec![]);
        let t = tabs.ctx.input(|i| (i.time - end) / 0.15);
        let current = egui::lerp(amount..=0., crate::glass::nav_content(t as f32));
        assert_eq!(text(&out, "Two").fallback_color, faded(current));
    }
}

#[test]
fn returning_after_unmount_starts_with_the_current_color() {
    let mut tabs = Tabs::new(Mode::Pills, false);
    let colors = crate::Colors::fixed(false);
    colors.apply(&tabs.ctx);
    tabs.animate = true;
    tabs.run(vec![]);
    tabs.selected = 1;
    tabs.run(vec![]);
    frame(&tabs.ctx, vec![], |_| {});
    let out = tabs.run(vec![]);
    assert_eq!(text(&out, "Two").fallback_color, colors.on_primary);
    assert_eq!(
        text(&out, "One").fallback_color,
        colors.on_surface_variant_summary
    );
}

#[test]
fn settled_rows_stop_requesting_repaints() {
    for mode in [Mode::Pills, Mode::Scroll, Mode::Segmented] {
        let mut tabs = Tabs::new(mode, false);
        tabs.animate = true;
        tabs.run(vec![]);
        tabs.selected = 2;
        tabs.run(vec![]);
        assert!(tabs.ctx.has_requested_repaint(), "{mode:?}");
        for _ in 0..150 {
            tabs.run(vec![]);
            if !tabs.ctx.has_requested_repaint() {
                break;
            }
        }
        assert!(!tabs.ctx.has_requested_repaint(), "{mode:?}");
    }
}

#[test]
fn inserting_a_segment_retargets_the_indicator_without_finishing_the_glass_fade() {
    for rtl in [false, true] {
        let ctx = Context::default();
        let texture = TextureId::User(109);
        let draw = |count, ramp| {
            let out = frame(&ctx, vec![], |ui| {
                ui.style_mut().animation_time = 0.2;
                let align = if rtl { Align::Max } else { Align::Min };
                ui.with_layout(Layout::top_down(align), |ui| {
                    ui.add(
                        GlassTabRow::new(&mut 1, &["A", "B", "C"][..count])
                            .segmented(true)
                            .shadow(false)
                            .stroke(false)
                            .track_color(Color32::TRANSPARENT)
                            .backdrop_texture(texture)
                            .surface_alpha(ramp),
                    );
                });
            });
            let opacity = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Mesh(mesh) if mesh.texture_id == texture => {
                        mesh.vertices.iter().map(|v| v.color.a()).max()
                    }
                    _ => None,
                })
                .unwrap_or(0);
            (chip(&out).center().x, opacity)
        };
        draw(2, 0.);
        draw(2, 1.);
        let (before, partial) = draw(2, 1.);
        let (moving, next) = draw(3, 1.);
        assert!(0 < partial && partial < next && next < 255);
        for _ in 0..90 {
            draw(3, 1.);
        }
        let (end, full) = draw(3, 1.);
        assert_eq!(full, 255);
        assert!(moving > before.min(end) && moving < before.max(end));
        assert!(!ctx.has_requested_repaint());
    }
}

#[test]
fn segment_tap_starts_idle_edges_at_zero_then_samples_press_before_release() {
    // Same input cadence as controls.py. Use the row's own measured slots,
    // independent of the demo's size, position and caption widths.
    for dark in [false, true] {
        let ctx = Context::default();
        crate::Colors::fixed(dark).apply(&ctx);
        let mut selected = 0;
        let mut draw = |events| {
            frame(&ctx, events, |ui| {
                ui.style_mut().animation_time = 0.2;
                ui.add(
                    GlassTabRow::new(&mut selected, &["A", "B"])
                        .segmented(true)
                        .dynamic_color(false)
                        .track_color(Color32::TRANSPARENT)
                        .shadow(false),
                );
            })
        };
        let idle = draw(vec![]);
        let initial = chip(&idle);
        let tap = text_slot(&idle, "B").center();
        let alpha = |frame: &FullOutput| fills(frame)[0].a();
        let rest = alpha(&idle);
        draw(vec![Event::PointerMoved(tap)]);
        let down = draw(vec![button(tap, true)]);
        assert_eq!(chip(&down), initial);
        let pressed = draw(vec![]);
        assert_eq!(alpha(&pressed), rest);
        let release = draw(vec![button(tap, false)]);
        let peak = if dark { 66. } else { 36. };
        let t = std::f64::consts::TAU * 0.016 / 0.2;
        let rise = 1. - (1. + t) * (-t).exp();
        let expected = (f64::from(rest) + (peak - f64::from(rest)) * rise).round() as u8;
        assert_eq!(alpha(&release), expected);
        for _ in 0..3 {
            assert_eq!(alpha(&draw(vec![])), expected);
        }
        for _ in 0..6 {
            draw(vec![]);
        }
        assert_eq!(alpha(&draw(vec![])), rest);
        for _ in 0..90 {
            draw(vec![]);
        }
        let end = chip(&draw(vec![]));
        assert!(end.contains(tap));
        let delta = end.left() - initial.left();
        let position = |z: f64, period: f64| {
            let theta = std::f64::consts::TAU * 0.016 / period;
            let b = (1. - z * z).sqrt();
            let response =
                1. - (-theta * z).exp() * ((theta * b).cos() + z / b * (theta * b).sin());
            (f64::from(delta) * response).round() as f32
        };
        let first = chip(&pressed);
        assert_eq!(
            first.left().round(),
            initial.left().round() + position(0.75, 0.5)
        );
        assert_eq!(
            first.right().round(),
            initial.right().round() + position(0.7, 0.4)
        );
        assert_eq!(first.height(), initial.height());
        assert!(!ctx.has_requested_repaint());
    }
}

#[test]
fn animated_indicator_reverses_and_settles_in_mirrored_positions() {
    let mut left = Tabs::new(Mode::Segmented, false);
    let mut right = Tabs::new(Mode::Segmented, true);
    left.animate = true;
    right.animate = true;
    let initial = chip(&left.run(vec![]));
    right.run(vec![]);
    let mirrored = |a: Rect, b: Rect| {
        assert!((a.left() + b.right() - 360.).abs() < 0.01, "{a:?} {b:?}");
        assert!((a.right() + b.left() - 360.).abs() < 0.01);
    };
    let mut tick = |target| {
        left.selected = target;
        right.selected = target;
        let a = chip(&left.run(vec![]));
        let b = chip(&right.run(vec![]));
        mirrored(a, b);
        a
    };
    let mid = tick(2);
    assert!(mid.center().x > initial.center().x && mid.center().x < 300.);
    assert!(mid.width() > initial.width());
    for _ in 0..4 {
        tick(2);
    }
    let returning = tick(0);
    assert!(returning.center().x > initial.center().x);
    for _ in 0..90 {
        tick(0);
    }
    assert!((tick(0).center().x - initial.center().x).abs() < 0.01);
}

#[test]
fn rtl_scroll_starts_at_the_right_and_keyboard_can_reveal_the_last_item() {
    let mut tabs = Tabs::new(Mode::Scroll, true);
    tabs.width = 154.;
    let first = tabs.run(vec![]);
    assert!(text(&first, "One").visual_bounding_rect().center().x > 300.);
    tabs.key(Key::Tab);
    tabs.run(vec![]);
    tabs.key(Key::End);
    for _ in 0..30 {
        tabs.run(vec![]);
    }
    let end = tabs.run(vec![]);
    assert_eq!(tabs.selected, 2);
    assert!(text(&end, "Three").visual_bounding_rect().center().x > 206.);
}

#[test]
fn crossing_and_reversing_in_one_frame_uses_each_delta_and_the_real_release() {
    for rtl in [false, true] {
        let pos = |x| pos2(if rtl { 360. - x } else { x }, 20.);
        let mut tabs = Tabs::new(Mode::Segmented, rtl);
        tabs.selected = 1;
        tabs.run(vec![]);
        let start = chip(&tabs.down(pos(161.)));
        let moved = chip(&tabs.run(vec![
            Event::PointerMoved(pos(310.)),
            Event::PointerMoved(pos(163.)),
        ]));
        // The second crossing drops the trail. The move back inside slop
        // still follows the finger by two points.
        let shift = if rtl { -2. } else { 2. };
        assert!((moved.center().x - start.center().x - shift).abs() < 0.01);
        assert!((moved.width() - start.width()).abs() < 0.01);
        tabs.run(vec![
            button(pos(300.), false),
            Event::PointerMoved(pos(50.)),
        ]);
        assert_eq!(tabs.selections, [2]);
        assert_eq!((tabs.selected, tabs.changed, tabs.clicked), (2, true, true));

        // A complete fast reverse swipe between repaints must also commit.
        tabs.run(vec![
            button(pos(300.), true),
            Event::PointerMoved(pos(50.)),
            button(pos(50.), false),
        ]);
        assert_eq!(tabs.selections, [0]);
        assert_eq!((tabs.selected, tabs.changed, tabs.clicked), (0, true, true));
    }
}

#[test]
fn segmented_selection_counts_pointer_motion_across_moving_layers() {
    for rtl in [false, true] {
        for shift in [-90., 90.] {
            for follows in [false, true] {
                let ctx = Context::default();
                let mut selected = 1;
                let mut activations = Vec::new();
                let mut draw = |translation, events| {
                    frame(&ctx, events, |ui| {
                        ctx.set_transform_layer(
                            ui.layer_id(),
                            egui::emath::TSTransform::from_translation(vec2(translation, 0.)),
                        );
                        let align = if rtl { Align::Max } else { Align::Min };
                        ui.with_layout(Layout::top_down(align), |ui| {
                            ui.add(
                                GlassTabRow::new(&mut selected, &["A", "B", "C"])
                                    .segmented(true)
                                    .on_select(|index| activations.push(index)),
                            );
                        });
                    })
                };
                let origin = chip(&draw(0., vec![])).center();
                draw(0., vec![Event::PointerMoved(origin), button(origin, true)]);
                let finger = if follows { shift } else { 0. };
                draw(
                    shift * 0.5,
                    vec![Event::PointerMoved(origin + vec2(finger * 0.5, 0.))],
                );
                draw(shift, vec![button(origin + vec2(finger, 0.), false)]);
                let expected = if !follows {
                    1
                } else if (shift > 0.) != rtl {
                    2
                } else {
                    0
                };
                assert_eq!(
                    activations,
                    [expected],
                    "rtl={rtl}, shift={shift}, follows={follows}"
                );
                assert_eq!(selected, expected);
            }
        }
    }
}

#[test]
fn density_change_drops_the_held_segment_and_accepts_the_next_gesture() {
    for rtl in [false, true] {
        let ctx = Context::default();
        let mut selected = 0;
        let mut draw = |density, events| {
            let mut fired = Vec::new();
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(360., 120.))),
                events,
                ..Default::default()
            };
            input
                .viewports
                .entry(input.viewport_id)
                .or_default()
                .native_pixels_per_point = Some(density);
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let align = if rtl { Align::Max } else { Align::Min };
                    ui.with_layout(Layout::top_down(align), |ui| {
                        ui.add(
                            GlassTabRow::new(&mut selected, &["A", "B", "C"])
                                .segmented(true)
                                .on_select(|i| fired.push(i)),
                        );
                    });
                });
            });
            (selected, fired)
        };
        let pos = pos2(if rtl { 60. } else { 300. }, 20.);
        draw(1., vec![]);
        draw(1., vec![Event::PointerMoved(pos), button(pos, true)]);
        draw(1.75, vec![]);
        assert_eq!(draw(1.75, vec![button(pos, false)]), (0, vec![]));
        draw(1.75, vec![button(pos, true)]);
        assert_eq!(draw(1.75, vec![button(pos, false)]), (2, vec![2]));
    }
}

#[test]
fn an_empty_glass_row_reserves_no_space_and_keeps_the_following_id() {
    for mode in [Mode::Segmented, Mode::Pills, Mode::Scroll] {
        let ctx = Context::default();
        let mut selected = 1;
        let mut next = None;
        for count in [2, 0, 1, 0, 2] {
            frame(&ctx, vec![], |ui| {
                ui.spacing_mut().item_spacing.y = 7.;
                let before = ui.next_widget_position();
                let labels = ["One", "Two"];
                let mut tabs = GlassTabRow::new(&mut selected, &labels[..count])
                    .scrollable(matches!(mode, Mode::Scroll));
                if matches!(mode, Mode::Segmented) {
                    tabs = tabs.segmented(true);
                }
                let row = ui.add(tabs);
                if count == 0 {
                    assert_eq!(ui.next_widget_position(), before);
                    assert_eq!(row.rect.size(), egui::Vec2::ZERO);
                }
                let after = ui.next_auto_id();
                assert_eq!(*next.get_or_insert(after), after);
                assert!(!row.changed());
            });
            assert_eq!(selected, 1);
        }
    }
}

#[test]
fn resizing_changes_the_dragged_width_but_preserves_the_down_time_hit_map() {
    for rtl in [false, true] {
        let pos = |x| pos2(if rtl { 360. - x } else { x }, 20.);
        let mut tabs = Tabs::new(Mode::Segmented, rtl);
        tabs.run(vec![]);
        tabs.down(pos(56.));
        tabs.width = 204.;
        let held = chip(&tabs.run(vec![Event::PointerMoved(pos(155.))]));
        assert!((held.width() - 57.6).abs() < 1., "{held:?}");
        // Width at down is 354. With a 198-point resized track, RTL
        // logicalX is 354 - (205 - 159), so the preview reaches its end.
        let expected = if rtl { 189.5 } else { 132.5 };
        assert!((held.center().x - expected).abs() < 0.51, "{held:?}");
        assert!(!tabs.changed && tabs.selections.is_empty());
        let released = chip(&tabs.up(pos(155.)));
        assert_eq!(tabs.selections, [1]);
        assert!((released.center().x - pos(102.).x).abs() < 0.51);
        // Rejection by the host must not cause a second write on settle.
        tabs.selected = 0;
        let rejected = chip(&tabs.run(vec![]));
        assert!((rejected.center().x - pos(33.5).x).abs() < 0.51);
        assert!(!tabs.changed && !tabs.clicked && tabs.selections.is_empty());
    }
}

#[test]
fn native_segments_wait_for_other_fingers_on_the_track_to_lift() {
    use egui::TouchPhase::{Cancel, End, Move, Start};
    for rtl in [false, true] {
        let touch = |id, phase, x| Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(id),
            phase,
            pos: pos2(if rtl { 360. - x } else { x }, 20.),
            force: None,
        };
        let mut tabs = Tabs::new(Mode::Segmented, rtl);
        tabs.run(vec![]);
        tabs.run(vec![touch(1, Start, 60.), touch(2, Start, 180.)]);
        tabs.run(vec![touch(1, Move, 180.)]);
        tabs.run(vec![touch(1, End, 300.)]);
        assert_eq!(tabs.selections, [2]);
        tabs.run(vec![touch(3, Start, 60.), touch(3, End, 60.)]);
        assert!(tabs.selections.is_empty() && !tabs.clicked);
        tabs.run(vec![touch(2, End, 60.)]);
        assert!(tabs.selections.is_empty());
        tabs.run(vec![touch(4, Start, 60.), touch(4, Cancel, 60.)]);
        assert!(tabs.selections.is_empty() && !tabs.clicked);
        tabs.run(vec![touch(5, Start, 60.), touch(5, End, 180.)]);
        assert_eq!(tabs.selections, [1]);
    }
}

#[test]
fn a_second_finger_cannot_cancel_or_redirect_the_captured_touch() {
    use egui::TouchPhase::{Cancel, End, Move, Start};
    let touch = |id, phase, pos| Event::Touch {
        device_id: egui::TouchDeviceId(1),
        id: egui::TouchId(id),
        phase,
        pos,
        force: None,
    };
    let mut tabs = Tabs::new(Mode::Segmented, false);
    let a = pos2(60., 20.);
    let b = pos2(300., 20.);
    tabs.run(vec![]);
    for cancel_owner in [false, true] {
        tabs.selected = 0;
        tabs.run(vec![
            button(a, true),
            touch(1, Start, a),
            touch(2, Start, b),
        ]);
        tabs.run(vec![
            touch(1, Move, b),
            touch(2, Move, a),
            touch(2, Cancel, a),
        ]);
        let phase = if cancel_owner { Cancel } else { End };
        tabs.run(vec![
            touch(1, phase, b),
            button(b, false),
            Event::PointerGone,
        ]);
        assert_eq!(tabs.selected, if cancel_owner { 0 } else { 2 });
        assert_eq!(tabs.clicked, !cancel_owner);
        assert_eq!(tabs.changed, !cancel_owner);
    }
}

#[test]
fn activations_are_delivered_once_across_repeated_layout_and_reselection() {
    let ctx = Context::default();
    let mut selected = 0;
    let mut draw = |events, reject| {
        let mut indices = vec![];
        let mut changed = false;
        let mut clicked = false;
        frame(&ctx, events, |ui| {
            let response = ui.add(
                GlassTabRow::new(&mut selected, &["A", "B", "C"])
                    .segmented(true)
                    .on_select(|i| indices.push(i)),
            );
            clicked = response.clicked();
            changed = response.changed();
            if ctx.current_pass_index() == 0 {
                if reject {
                    selected = 0;
                }
                ctx.request_discard("Remeasure glass tabs");
            }
        });
        (selected, changed, clicked, indices)
    };
    let a = pos2(60., 20.);
    let b = pos2(300., 20.);
    draw(vec![], false);
    assert_eq!(
        draw(vec![button(a, true), button(a, false)], false),
        (0, false, true, vec![0])
    );
    assert_eq!(
        draw(
            vec![
                button(a, true),
                button(a, false),
                button(b, true),
                button(b, false)
            ],
            true
        ),
        (0, true, true, vec![0, 2])
    );
    assert_eq!(draw(vec![], false), (0, false, false, vec![]));
}

#[test]
fn pill_release_never_activates_a_replacement_in_the_same_slot() {
    for (scroll, rtl) in [(false, false), (false, true), (true, false), (true, true)] {
        let ctx = Context::default();
        let draw = |events, middle: &str| {
            let mut requests = Vec::new();
            let out = frame(&ctx, events, |ui| {
                let align = if rtl { Align::Max } else { Align::Min };
                ui.with_layout(Layout::top_down(align), |ui| {
                    let response = ui.add(
                        GlassTabRow::new(&mut 1, &["A", middle, "C"])
                            .scrollable(scroll)
                            .shadow(false)
                            .width(if scroll { 168. } else { 360. })
                            .on_select(|i| requests.push(i)),
                    );
                    assert!(!response.changed());
                    assert_eq!(response.clicked(), !requests.is_empty());
                });
            });
            (out, requests)
        };
        let start = text_slot(&draw(vec![], "B").0, "B").center();
        let down = || vec![Event::PointerMoved(start), button(start, true)];
        let up = || vec![button(start, false)];
        draw(down(), "B");
        assert!(draw(up(), "X").1.is_empty());
        draw(down(), "X");
        draw(vec![], "B");
        assert!(draw(up(), "X").1.is_empty());
        draw(down(), "X");
        assert_eq!(draw(up(), "X").1, [1]);
    }
}

#[test]
fn keyboard_focus_follows_the_label_until_removed() {
    for (mode, key) in [Mode::Pills, Mode::Scroll, Mode::Segmented]
        .into_iter()
        .flat_map(|mode| [Key::Space, Key::Enter].map(|key| (mode, key)))
    {
        let ctx = Context::default();
        let draw = |events, labels: &[&str]| {
            let mut requests = Vec::new();
            frame(&ctx, events, |ui| {
                let mut selected = 0;
                let tabs = GlassTabRow::new(&mut selected, labels)
                    .width(320.)
                    .controlled(true)
                    .on_select(|i| requests.push(i));
                let response = ui.add(match mode {
                    Mode::Pills => tabs,
                    Mode::Scroll => tabs.scrollable(true),
                    Mode::Segmented => tabs.segmented(true),
                });
                assert!(!response.changed());
                assert_eq!(response.clicked(), !requests.is_empty());
            });
            requests
        };
        let original = ["A", "B", "C"];
        let moved = ["B", "A", "C"];
        draw(vec![], &original);
        draw(
            vec![key_event(Key::Tab, true), key_event(Key::Tab, false)],
            &original,
        );
        draw(vec![], &original);
        assert!(draw(vec![key_event(key, true)], &original).is_empty());
        assert_eq!(draw(vec![key_event(key, false)], &moved), [1]);
        assert!(draw(vec![key_event(key, true)], &moved).is_empty());
        assert!(draw(vec![key_event(key, false)], &["B", "X", "C"]).is_empty());
    }
}

#[test]
fn disabling_a_glass_row_for_one_frame_cancels_space_even_if_focus_returns() {
    for mode in [Mode::Pills, Mode::Scroll, Mode::Segmented] {
        let mut tabs = Tabs::new(mode, false);
        tabs.run(vec![]);
        tabs.key(Key::Tab);
        tabs.run(vec![]);
        let owner = tabs.ctx.memory(|m| m.focused().unwrap());
        tabs.run(vec![key_event(Key::Space, true)]);
        tabs.enabled = false;
        tabs.run(vec![]);
        assert!(!tabs.ctx.memory(|m| m.has_focus(owner)));
        tabs.enabled = true;
        tabs.ctx.memory_mut(|m| m.request_focus(owner));
        tabs.run(vec![key_event(Key::Space, false)]);
        assert!(tabs.selections.is_empty() && !tabs.clicked);
        tabs.key(Key::Space);
        assert_eq!(tabs.selections, [0]);
    }
}

#[test]
fn keyboard_activation_requires_a_matching_press_on_the_same_tab() {
    for mode in [Mode::Pills, Mode::Scroll, Mode::Segmented] {
        for key in [Key::Space, Key::Enter] {
            let mut tabs = Tabs::new(mode, false);
            tabs.selected = 2;
            tabs.run(vec![]);
            tabs.key(Key::Tab);
            tabs.run(vec![]);
            tabs.run(vec![key_event(key, false)]);
            assert!(tabs.selections.is_empty() && !tabs.clicked);
            tabs.run(vec![key_event(key, true)]);
            assert!(tabs.selections.is_empty() && !tabs.clicked);
            tabs.key(Key::Tab);
            tabs.run(vec![key_event(key, false)]);
            assert!(tabs.selections.is_empty() && !tabs.clicked);
            tabs.key(key);
            assert_eq!(tabs.selections, [1], "{mode:?} {key:?}");
            assert!(tabs.clicked && tabs.changed);
        }
    }
}

#[test]
fn weighted_labels_assign_the_rounding_pixel_to_the_logical_first_child() {
    for rtl in [false, true] {
        for (mode, widths) in [
            (Mode::Pills, [79., 80., 80.]),
            (Mode::Segmented, [81., 80., 80.]),
        ] {
            let mut tabs = Tabs::new(mode, rtl);
            tabs.width = 359.;
            let out = tabs.run(vec![]);
            let actual =
                ["One", "Two", "Three"].map(|name| text(&out, name).galley.job.wrap.max_width);
            assert_eq!(actual, widths);
        }
    }
}

#[test]
fn scoped_type_is_used_for_both_the_scroll_measurement_and_visible_labels() {
    use crate::typography::{TextStyle, TextStyles};
    let ctx = Context::default();
    let styles = TextStyles {
        subtitle: TextStyle::new(21.).bold(),
        body2: TextStyle::new(12.),
        ..Default::default()
    };
    let draw = |mut selected| {
        frame(&ctx, vec![], |ui| {
            styles.scope(ui, |ui| {
                ui.add(
                    GlassTabRow::new(&mut selected, &["MMMM", "II"])
                        .min_tab_width(1.)
                        .scrollable(true),
                );
            });
        })
    };
    let active = draw(0);
    let inactive = draw(1);
    let a = &text(&active, "MMMM").galley;
    let b = &text(&inactive, "MMMM").galley;
    assert_eq!(a.job.sections[0].format.font_id.size, 21.);
    assert_eq!(b.job.sections[0].format.font_id.size, 12.);
    assert!(!a.elided && !b.elided);
    // GalleyCache rounds a finite wrap width to integer points. Check
    // the actual fractional slot against the unwrapped font advance.
    let slot = text_slot(&active, "MMMM");
    assert_eq!(slot.width(), a.intrinsic_size().x);
    assert_eq!(slot, text_slot(&inactive, "MMMM"));
    assert_eq!(a.job.wrap.max_width, slot.width().round());
    assert_eq!(b.job.wrap.max_width, slot.width().round());
}

#[test]
fn segmented_drag_owns_the_pointer_inside_a_horizontal_scroller() {
    for rtl in [false, true] {
        let ctx = Context::default();
        let mut selected = if rtl { 0 } else { 2 };
        let mut draw = |events| {
            let mut changed = false;
            frame(&ctx, events, |ui| {
                let scroll = egui::ScrollArea::horizontal().show(ui, |ui| {
                    ui.set_min_width(720.);
                    let row = Rect::from_min_size(ui.next_widget_position(), vec2(360., 40.));
                    let align = if rtl { Align::Max } else { Align::Min };
                    let mut page = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(row)
                            .layout(Layout::top_down(align)),
                    );
                    changed |= page
                        .add(GlassTabRow::new(&mut selected, &["A", "B", "C"]).segmented(true))
                        .changed();
                    ui.advance_cursor_after_rect(row);
                });
                assert_eq!(scroll.state.offset.x, 0.);
            });
            (selected, changed)
        };
        let left = pos2(60., 20.);
        let right = pos2(300., 20.);
        draw(vec![]);
        draw(vec![]);
        draw(vec![Event::PointerMoved(right), button(right, true)]);
        draw(vec![Event::PointerMoved(pos2(180., 20.))]);
        draw(vec![Event::PointerMoved(left)]);
        let target = if rtl { 2 } else { 0 };
        assert_eq!(draw(vec![button(left, false)]), (target, true));
    }
}

#[test]
fn scroll_padding_follows_both_logical_ends_and_reclamps_on_resize() {
    for rtl in [false, true] {
        let ctx = Context::default();
        let mut selected = 0;
        let mut draw = |events, width, start, end| {
            frame(&ctx, events, |ui| {
                let align = if rtl { Align::Max } else { Align::Min };
                ui.with_layout(Layout::top_down(align), |ui| {
                    let row = ui.add(
                        GlassTabRow::new(&mut selected, &["A", "B", "C"])
                            .width(width)
                            .content_padding(start, end)
                            .vertical_content_padding(5., 7.)
                            .scrollable(true),
                    );
                    assert_eq!(row.rect.size(), vec2(width, 52.));
                });
            })
        };
        let center = |out: &FullOutput, label: &str| {
            let pos = text_slot(out, label).center();
            pos2(if rtl { 360. - pos.x } else { pos.x }, pos.y)
        };
        let key = |k| vec![key_event(k, true), key_event(k, false)];
        let first = draw(vec![], 160., 24., 8.);
        assert_eq!(center(&first, "A"), pos2(24. + 38., 25.));
        draw(key(Key::Tab), 160., 24., 8.);
        draw(vec![], 160., 24., 8.);
        draw(key(Key::End), 160., 24., 8.);
        for _ in 0..35 {
            draw(vec![], 160., 24., 8.);
        }
        let last = draw(vec![], 160., 24., 8.);
        assert_eq!(center(&last, "C"), pos2(160. - 8. - 38., 25.));
        let smaller = draw(vec![], 160., 4., 2.);
        assert_eq!(center(&smaller, "C"), pos2(160. - 2. - 38., 25.));
        let wide = draw(vec![], 360., 24., 8.);
        assert_eq!(center(&wide, "A"), center(&first, "A"));
        assert_eq!(center(&wide, "C"), pos2(24. + 2. * 88. + 38., 25.));
    }
}

#[test]
fn scroll_padding_is_outside_tab_hits_and_ignored_by_other_modes() {
    let ctx = Context::default();
    let mut selected = 1;
    let mut draw = |events| {
        frame(&ctx, events, |ui| {
            ui.add(
                GlassTabRow::new(&mut selected, &["A", "B"])
                    .scrollable(true)
                    .content_padding(24., 8.)
                    .vertical_content_padding(8., 8.)
                    .shadow(false),
            );
        });
        selected
    };
    draw(vec![]);
    for (point, expected) in [
        (pos2(12., 28.), 1),
        (pos2(62., 3.), 1),
        (pos2(62., 53.), 1),
        (pos2(62., 28.), 0),
    ] {
        draw(vec![Event::PointerMoved(point), button(point, true)]);
        assert_eq!(draw(vec![button(point, false)]), expected);
    }
    for segmented in [false, true] {
        let compare = |padded| {
            frame(&ctx, vec![], |ui| {
                let mut current = 0;
                let row = GlassTabRow::new(&mut current, &["A", "B"]).segmented(segmented);
                let row = if padded {
                    row.content_padding(24., 8.)
                        .vertical_content_padding(8., 8.)
                } else {
                    row
                };
                assert_eq!(ui.add(row).rect.height(), GlassTabRow::HEIGHT);
            })
        };
        assert_eq!(
            text_slot(&compare(true), "A"),
            text_slot(&compare(false), "A")
        );
    }
}

#[test]
fn scroll_keeps_its_logical_distance_when_tabs_or_viewport_change() {
    for rtl in [false, true] {
        let ctx = Context::default();
        let mut selected = 0;
        let labels = ["One", "A longer label", "End", "Four"];
        let mut draw = |events, count, width| {
            frame(&ctx, events, |ui| {
                let align = if rtl { Align::Max } else { Align::Min };
                ui.with_layout(Layout::top_down(align), |ui| {
                    ui.add(
                        GlassTabRow::new(&mut selected, &labels[..count])
                            .scrollable(true)
                            .shadow(false)
                            .width(width),
                    );
                });
            })
        };
        let key = |k| vec![key_event(k, true), key_event(k, false)];
        draw(vec![], 3, 155.);
        draw(key(Key::Tab), 3, 155.);
        draw(vec![], 3, 155.);
        draw(key(Key::End), 3, 155.);
        for _ in 0..35 {
            draw(vec![], 3, 155.);
        }
        let before = draw(vec![], 3, 155.);
        let after = draw(vec![], 4, 155.);
        assert_eq!(text(&before, "End").pos, text(&after, "End").pos);
        let wide = draw(vec![], 3, 360.);
        let x = text(&wide, "One").pos.x;
        assert!((x - if rtl { 322. } else { 38. }).abs() < 0.01, "{x}");
    }
}

#[test]
fn scroll_shadows_have_the_float_reach_without_an_extra_tab_inset() {
    let ctx = Context::default();
    for (shadow, alpha) in [(false, 1.), (true, 0.), (true, 0.5), (true, 1.)] {
        let out = frame(&ctx, vec![], |ui| {
            ui.with_layout(Layout::top_down(Align::Center), |ui| {
                ui.add(
                    GlassTabRow::new(&mut 0, &["A", "B", "C"])
                        .width(200.)
                        .shadow(shadow)
                        .stroke(false)
                        .scrollable(true)
                        .backdrop_texture(TextureId::User(77))
                        .surface_alpha(alpha),
                );
            });
        });
        assert_eq!(text(&out, "A").pos.x, 118.);
        let mesh = out.shapes.iter().find_map(|s| match &s.shape {
            Shape::Mesh(m) if m.texture_id == TextureId::default() => Some((m, s.clip_rect)),
            _ => None,
        });
        if shadow && alpha > 0. {
            let (mesh, clip) = mesh.unwrap();
            assert_eq!(clip.x_range(), egui::Rangef::new(72., 288.));
            let left = mesh
                .vertices
                .iter()
                .map(|v| v.pos.x)
                .fold(f32::INFINITY, f32::min);
            assert!((left - 72.).abs() < 0.1, "{left}");
            let peak = mesh.vertices.iter().map(|v| v.color.a()).max().unwrap();
            assert_eq!(
                peak,
                crate::GlassShadow::FLOAT.color.gamma_multiply(alpha).a()
            );
        } else {
            assert!(mesh.is_none());
        }
    }
}

#[test]
fn cached_tab_layers_follow_the_viewport_texture_and_motion_lifetime() {
    use std::sync::Arc;

    for mode in [Mode::Pills, Mode::Scroll, Mode::Segmented] {
        let ctx = Context::default();
        let draw = |mut current, texture, width| {
            let out = frame(&ctx, vec![], |ui| {
                let tabs = GlassTabRow::new(&mut current, &["A", "B"])
                    .width(width)
                    .backdrop_texture(TextureId::User(texture));
                ui.add(match mode {
                    Mode::Scroll => tabs.scrollable(true),
                    Mode::Segmented => tabs.segmented(true),
                    Mode::Pills => tabs,
                });
            });
            out.shapes
                .into_iter()
                .filter_map(|s| match s.shape {
                    Shape::Mesh(mesh) => Some(mesh),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let first = draw(0, 91, 300.);
        let selected = draw(1, 91, 300.);
        assert_eq!(
            first.len(),
            if matches!(mode, Mode::Segmented) {
                3
            } else {
                6
            }
        );
        assert_eq!(first.len(), selected.len());
        for (before, after) in first.iter().zip(&selected) {
            assert!(Arc::ptr_eq(before, after), "{mode:?}");
        }
        let replaced = draw(1, 92, 300.);
        for (before, after) in first.iter().zip(&replaced) {
            if before.texture_id == TextureId::User(91) {
                assert_eq!(after.texture_id, TextureId::User(92));
            } else {
                assert!(Arc::ptr_eq(before, after));
            }
        }
        if !matches!(mode, Mode::Scroll) {
            let resized = draw(1, 92, 240.);
            for (before, after) in replaced.iter().zip(&resized) {
                assert!(!Arc::ptr_eq(before, after));
            }
        }
        frame(&ctx, vec![], |_| {});
        let remounted = draw(1, 92, 300.);
        for (before, after) in replaced.iter().zip(&remounted) {
            assert!(!Arc::ptr_eq(before, after));
        }
    }
}

#[test]
fn primary_pill_rim_is_deferred_and_reuses_its_full_strength_profile() {
    use std::sync::Arc;

    for scrollable in [false, true] {
        let ctx = Context::default();
        let draw = |alpha| {
            let out = frame(&ctx, vec![], |ui| {
                ui.add(
                    GlassTabRow::new(&mut 0, &["A", "B"])
                        .scrollable(scrollable)
                        .shadow(false)
                        .alpha(alpha)
                        .edge_stroke(None),
                );
            });
            let mut shapes = out.shapes.into_iter().map(|s| s.shape);
            assert!(shapes.any(|s| matches!(s, Shape::Text(t) if t.galley.text() == "B")));
            shapes.find_map(|s| match s {
                Shape::Mesh(m) => Some(m),
                _ => None,
            })
        };
        let full = draw(1.).unwrap();
        let half = draw(0.5).unwrap();
        assert!(full.vertices.iter().any(|v| v.color.r() > 0));
        assert!(
            full.vertices
                .iter()
                .zip(&half.vertices)
                .all(|(a, b)| { a.pos == b.pos && a.color.gamma_multiply(0.5) == b.color })
        );
        assert!(Arc::ptr_eq(&full, &draw(1.).unwrap()));
        assert!(draw(0.).is_none());
    }
}
