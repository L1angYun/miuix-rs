// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{
    CentralPanel, Context, Event, Frame, FullOutput, Modifiers, PointerButton, Pos2, RawInput,
    Rect, Shape, pos2,
};

struct Page {
    ctx: Context,
    examples: Examples,
    top: bool,
    glass: bool,
    height: f32,
    time: f64,
    back: bool,
    window: bool,
    output: FullOutput,
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    }
}

impl Page {
    fn new(animated: bool) -> Self {
        let ctx = Context::default();
        miuix::Palette::LIGHT.apply(&ctx);
        if !animated {
            ctx.style_mut(|s| s.animation_time = 0.);
        }
        let mut page = Self {
            ctx,
            examples: Examples::default(),
            top: true,
            glass: true,
            height: 840.,
            time: 0.,
            back: false,
            window: false,
            output: FullOutput::default(),
        };
        page.frame(0., vec![]);
        page.frame(0.016, vec![]);
        page
    }

    fn frame(&mut self, dt: f64, events: Vec<Event>) {
        self.time += dt;
        self.output = self.ctx.run(
            RawInput {
                time: Some(self.time),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., self.height))),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    self.back = self.examples.show_refresh_styled(
                        ui,
                        Header::unobstructed(self.top, self.glass, self.glass),
                    );
                });
            },
        );
        self.window = miuix::take_window_popup(&self.ctx);
    }

    fn find(&self, name: &str) -> Option<Pos2> {
        self.output.shapes.iter().find_map(|s| {
            let Shape::Text(text) = &s.shape else {
                return None;
            };
            let p = text.visual_bounding_rect().center();
            (text.galley.text() == name && s.clip_rect.contains(p)).then_some(p)
        })
    }

    fn label(&self, name: &str) -> Pos2 {
        self.find(name)
            .unwrap_or_else(|| panic!("missing visible label {name:?} at {}s", self.time))
    }

    fn press(&mut self, at: Pos2) {
        self.frame(0.016, vec![Event::PointerMoved(at), button(at, true)]);
    }

    fn click(&mut self, at: Pos2) {
        self.press(at);
        self.frame(0.016, vec![button(at, false)]);
    }
}

#[test]
fn progress_is_passive_and_displays_the_current_damped_sample() {
    let mut page = Page::new(false);
    let start = page.label("Pull Progress");
    page.click(start);
    assert!(!page.examples.refresh.refreshing);
    page.label("0%");
    page.press(start);
    for distance in [51., 112., 157.] {
        let p = start + vec2(0., distance);
        page.frame(0.016, vec![Event::PointerMoved(p)]);
        let percent = ((1. - (1. - distance / 840.).powi(3)) * 100.) as u32;
        let value = page.label(&format!("{percent}%"));
        assert!((value.y - page.label("Pull Progress").y).abs() < 3.);
        assert!(page.find("0%").is_none());
    }
    page.label("Release to refresh");
    page.frame(0.016, vec![button(start + vec2(0., 157.), false)]);
    page.label("Refreshing...");
    page.label("12%");
    page.frame(0.099, vec![]);
    assert_eq!(page.examples.refresh.count, 6);
    page.frame(0.002, vec![]);
    page.label("0%");
    assert_eq!(page.examples.refresh.count, 12);
    page.frame(1., vec![]);
    assert_eq!(page.examples.refresh.count, 12);
}

#[test]
fn toolbar_refresh_is_single_flight_and_back_and_visibility_work() {
    let mut page = Page::new(false);
    let top = page.label("Pull Progress").y;
    let refresh = pos2(386., 34.);
    page.click(refresh);
    page.label("Refreshing...");
    let finish = page.examples.refresh.finish;
    page.click(refresh);
    assert_eq!(page.examples.refresh.finish, finish);
    page.frame(0.069, vec![]);
    assert_eq!(page.examples.refresh.count, 12);
    page.click(pos2(34., 34.));
    assert!(page.back);
    page.top = false;
    page.frame(0.016, vec![]);
    assert!(!page.back);
    assert!(page.label("Pull Progress").y < top - 80.);
    page.click(refresh);
    assert!(!page.examples.refresh.refreshing);
}

#[test]
fn a_second_toolbar_load_can_finish_during_the_first_header_collapse() {
    let mut page = Page::new(true);
    let start = page.label("Pull Progress").y;
    let refresh = pos2(386., 34.);
    page.click(refresh);
    for _ in 0..6 {
        page.frame(0.016, vec![]);
    }
    page.frame(0.005, vec![]);
    assert_eq!(page.examples.refresh.count, 12);
    let expanded = page.label("Pull Progress").y;
    assert!(expanded > start);

    // PullToRefreshPage.kt completes a load in 100 ms. The original
    // 200 ms completion continues even when a second load starts.
    page.click(refresh);
    assert!(page.examples.refresh.refreshing);
    let closing = page.label("Pull Progress").y;
    assert!(closing < expanded);
    page.frame(0.101, vec![]);
    assert_eq!(page.examples.refresh.count, 18);
    assert!(!page.examples.refresh.refreshing);
    assert!(page.label("Pull Progress").y < closing);
    page.frame(0.070, vec![]);
    assert_eq!(page.label("Pull Progress").y, start);
}

#[test]
fn a_short_refresh_list_can_scroll_the_title_and_return_without_pulling() {
    for glass in [false, true] {
        let mut page = Page::new(false);
        page.height = 1400.;
        page.glass = glass;
        page.frame(0.016, vec![]);
        let original = page.label("Pull Progress");
        let start = page.label("WindowDropdownPref 6");
        let mut drag = |from: Pos2, to: Pos2| {
            page.press(from);
            page.frame(0.016, vec![Event::PointerMoved(to)]);
            page.frame(0.016, vec![button(to, false)]);
            page.frame(0.016, vec![]);
            assert!(!page.examples.refresh.refreshing);
            page.label("0%");
            page.label("Pull Progress")
        };
        // Elastic movement alone disappears on release. The collapsed
        // title must keep the list higher until the reverse drag.
        let collapsed = drag(start, pos2(start.x, original.y));
        assert!(collapsed.y < original.y);
        assert_eq!(drag(collapsed, original), original);
    }
}

#[test]
fn classic_toolbar_stays_interactive_when_scrolled() {
    let mut page = Page::new(false);
    let start = page.label("Pull Progress");
    page.glass = false;
    page.frame(0.016, vec![]);
    assert_eq!(page.label("Pull Progress"), start);
    page.click(pos2(386., 34.));
    assert!(page.examples.refresh.refreshing);
    page.frame(0.101, vec![]);
    page.frame(0.016, vec![]);
    let from = page.label("WindowDropdownPref 4");
    let to = from - vec2(0., 105.);
    page.press(from);
    page.frame(0.016, vec![Event::PointerMoved(to)]);
    page.frame(0.016, vec![button(to, false)]);
    page.frame(0.016, vec![]);
    let row = page.label("WindowDropdownPref 4");
    assert!(
        (row.y - to.y).abs() < 1.,
        "from={from:?}, to={to:?}, row={row:?}"
    );
    assert!(page.label(TITLE).y < 60.);
    page.click(pos2(34., 34.));
    assert!(page.back);
}

#[test]
fn drag_settles_before_loading_then_completes_and_collapses_once() {
    let mut page = Page::new(true);
    let start = page.label("Pull Progress");
    let end = start + vec2(0., 160.);
    page.press(start);
    page.frame(0.016, vec![Event::PointerMoved(end)]);
    page.frame(0.016, vec![button(end, false)]);
    assert!(!page.examples.refresh.refreshing);
    page.label("Release to refresh");
    for _ in 0..50 {
        page.frame(0.016, vec![]);
        if page.examples.refresh.refreshing {
            break;
        }
    }
    let y = page.label("Refreshing...").y;
    assert!(y > start.y);
    page.frame(0.099, vec![]);
    assert_eq!(page.examples.refresh.count, 6);
    let at_rest = page.label("Pull Progress").y;
    page.frame(0.002, vec![]);
    page.label("Refreshed successfully");
    assert_eq!(page.examples.refresh.count, 12);
    assert!((page.label("Pull Progress").y - at_rest).abs() < 0.1);
    page.frame(0.1, vec![]);
    let u = 0.5_f32.cbrt();
    let expected = start.y + 56. * (1. - u * u * (1.11 - 0.11 * u));
    assert!((page.label("Pull Progress").y - expected).abs() < 1.);
    page.frame(0.101, vec![]);
    assert_eq!(page.label("Pull Progress").y, start.y);
    assert!(!page.examples.refresh.refreshing);
}

#[test]
fn threshold_has_five_marks_and_accepts_intermediate_values() {
    let mut page = Page::new(false);
    page.label("25%");
    let ticks: Vec<_> = page
        .output
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            Shape::Circle(circle) if (circle.radius - 28. / 7.5).abs() < 0.01 => {
                Some(circle.center)
            }
            _ => None,
        })
        .collect();
    assert_eq!(ticks.len(), 5);
    for (point, mark) in ticks.iter().zip(THRESHOLD_MARKS) {
        assert!(point.distance(ticks[0].lerp(ticks[4], *mark)) < 0.01);
    }
    page.click(ticks[0].lerp(ticks[4], 0.636));
    page.frame(0.016, vec![]);
    page.label("64%");
    let at = page.label("Pull Progress");
    let end = at + vec2(0., 160.);
    page.press(at);
    page.frame(0.016, vec![Event::PointerMoved(end)]);
    page.label("Pull down to refresh");
    page.frame(0.016, vec![button(end, false)]);
    assert!(!page.examples.refresh.refreshing);
}

#[test]
fn alternating_dropdowns_use_different_surfaces_with_one_selection() {
    let mut page = Page::new(false);
    for n in 1..=6 {
        let name = if n % 2 == 0 { "Window" } else { "Overlay" };
        page.label(&format!("{name}DropdownPref {n}"));
    }
    for (title, index, window) in [
        ("OverlayDropdownPref 1", 2, false),
        ("WindowDropdownPref 2", 3, true),
    ] {
        page.click(page.label(title));
        page.frame(0.016, vec![]);
        page.frame(0.016, vec![]);
        assert!(egui::Popup::is_any_open(&page.ctx));
        assert_eq!(page.window, window);
        page.click(page.label(OPTIONS[index]));
        page.frame(0.016, vec![]);
        assert_eq!(page.examples.refresh.selected, index);
        assert!(!egui::Popup::is_any_open(&page.ctx));
        assert!(!page.window);
        let values = page
            .output
            .shapes
            .iter()
            .filter(
                |s| matches!(&s.shape, Shape::Text(text) if text.galley.text() == OPTIONS[index]),
            )
            .count();
        assert_eq!(values, 6);
    }
}
