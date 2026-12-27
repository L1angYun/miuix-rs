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
    dynamic: Option<bool>,
    slop: Option<f32>,
    changed: bool,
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
            dynamic: None,
            slop: None,
            changed: false,
        }
    }

    fn run(&mut self, events: Vec<Event>) -> FullOutput {
        self.changed = false;
        frame(&self.ctx, events, |ui| {
            if self.animate {
                ui.style_mut().animation_time = 0.2;
            }
            let align = if self.rtl { Align::Max } else { Align::Min };
            ui.with_layout(Layout::top_down(align), |ui| {
                let mut tabs = GlassTabRow::new(&mut self.selected, &["One", "Two", "Three"])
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
                self.changed |= ui.add(tabs).changed();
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
        self.run(
            [true, false]
                .map(|pressed| Event::Key {
                    key,
                    pressed,
                    repeat: false,
                    physical_key: None,
                    modifiers: Modifiers::NONE,
                })
                .into(),
        )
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
    // ScrollArea registers its drag target after measuring overflow.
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
    let slot = |f: &FullOutput| {
        f.shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == "Two" => Some(s.clip_rect),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(slot(&active), slot(&inactive));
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
