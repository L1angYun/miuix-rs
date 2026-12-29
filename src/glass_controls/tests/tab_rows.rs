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
fn desktop_tab_captions_center_left_origin_runs_in_both_directions() {
    for rtl in [false, true] {
        let mut tabs = Tabs::new(Mode::Segmented, rtl);
        // Platform layout requires a registered family, even in a
        // deterministic test that uses egui's bundled face.
        let mut fonts = egui::FontDefinitions::default();
        let default = fonts.families[&egui::FontFamily::Proportional].clone();
        fonts
            .families
            .insert(crate::typography::FontWeight::Normal.family(), default);
        tabs.ctx.set_fonts(fonts);
        crate::typography::set_platform_metrics(&tabs.ctx, true);
        let out = tabs.run(vec![]);
        for label in ["One", "Two", "Three"] {
            let run = text(&out, label);
            assert_eq!(run.galley.job.halign, Align::Min);
            let bounds = run.galley.rect.translate(run.pos.to_vec2());
            assert!((bounds.center().x - text_slot(&out, label).center().x).abs() <= 1.);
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
fn resizing_changes_the_dragged_width_but_preserves_the_down_time_hit_map() {
    for rtl in [false, true] {
        let pos = |x| pos2(if rtl { 360. - x } else { x }, 20.);
        let mut tabs = Tabs::new(Mode::Segmented, rtl);
        tabs.run(vec![]);
        tabs.down(pos(56.));
        tabs.width = 204.;
        let held = chip(&tabs.run(vec![Event::PointerMoved(pos(155.))]));
        assert!((held.width() - 57.6).abs() < 1., "{held:?}");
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
