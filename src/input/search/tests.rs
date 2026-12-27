// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{CentralPanel, Context, FullOutput, Pos2, RawInput, Shape};

fn frame(
    ctx: &Context,
    time: f64,
    events: Vec<Event>,
    mut draw: impl FnMut(&mut Ui) -> SearchBarResponse,
) -> (SearchBarResponse, FullOutput) {
    let mut response = None;
    let out = ctx.run(
        RawInput {
            time: Some(time),
            events,
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default().show(ctx, |ui| response = Some(draw(ui)));
        },
    );
    (response.unwrap(), out)
}

fn click(pos: Pos2) -> Vec<Event> {
    let button = |pressed| Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    };
    vec![Event::PointerMoved(pos), button(true), button(false)]
}

fn key(key: Key) -> Vec<Event> {
    [true, false]
        .map(|pressed| Event::Key {
            key,
            pressed,
            repeat: false,
            physical_key: None,
            modifiers: Modifiers::NONE,
        })
        .to_vec()
}

fn ink(out: &FullOutput, value: &str) -> Option<Color32> {
    out.shapes.iter().find_map(|s| match &s.shape {
        Shape::Text(t) if t.galley.job.text == value => Some(
            t.override_text_color
                .unwrap_or(t.fallback_color)
                .gamma_multiply(t.opacity_factor),
        ),
        _ => None,
    })
}

#[test]
fn controlled_focus_and_back_are_requests_and_an_empty_expanded_field_has_no_hint() {
    let ctx = Context::default();
    let mut query = String::new();
    let mut show = |time, events, expanded| {
        frame(&ctx, time, events, |ui| {
            SearchBar::new(&mut query)
                .hint("Find")
                .width(240.)
                .expanded(expanded)
                .show(ui)
        })
    };
    let (initial, out) = show(0., vec![], false);
    assert!(ink(&out, "Find").is_some());
    assert!(!initial.response.has_focus());
    assert_eq!(
        initial.field_rect,
        initial.response.rect.shrink2(vec2(12., 0.))
    );
    let (pressed, _) = show(0.01, click(initial.field_rect.center()), false);
    assert_eq!(pressed.expanded_change, Some(true));
    assert!(!pressed.expanded);
    let (open, out) = show(0.02, vec![], true);
    assert!(open.response.has_focus());
    assert_eq!(open.expanded_change, None);
    assert_eq!(ink(&out, "Find"), None);
    let (dismiss, _) = show(0.04, key(Key::Escape), true);
    assert!(dismiss.expanded);
    assert_eq!(dismiss.expanded_change, Some(false));
    let (closing, out) = show(0.05, vec![], false);
    assert!(closing.response.has_focus());
    assert!(ink(&out, "Find").is_some());
    let (closed, _) = show(0.16, vec![], false);
    assert!(!closed.response.has_focus());
    assert!(!closed.response.changed());
}

#[test]
fn collapse_fades_after_the_delay_and_reexpansion_cancels_cleanup() {
    let ctx = Context::default();
    let mut query = String::from("Query");
    let mut show = |time, expanded| {
        frame(&ctx, time, vec![], |ui| {
            SearchBar::new(&mut query).expanded(expanded).show(ui)
        })
    };
    let (r, _) = show(0., true);
    assert!(r.response.has_focus());
    show(0.02, false);
    let (held, out) = show(0.11, false);
    assert!(held.response.has_focus());
    let start = ink(&out, "Query").unwrap();
    let (fading, out) = show(0.19, false);
    assert!(fading.response.has_focus());
    assert!(!fading.response.changed());
    assert!(ink(&out, "Query").unwrap().a() < start.a());
    let (again, out) = show(0.20, true);
    assert!(again.response.has_focus());
    assert_eq!(ink(&out, "Query"), Some(start));
    let (again, _) = show(1., true);
    assert!(again.clear.is_some());
    show(1.1, false);
    let (done, _) = show(1.45, false);
    assert!(done.response.changed());
    assert!(!done.response.has_focus());
    assert!(done.clear.is_none());
    let (next, _) = show(1.5, false);
    assert!(!next.response.changed());
    assert!(query.is_empty());
}

#[test]
fn externally_populated_inactive_queries_survive_disabled_and_unfocused_frames() {
    let ctx = Context::default();
    let mut query = "keep".to_owned();
    let mut show = |time, expanded, enabled| {
        frame(&ctx, time, vec![], |ui| {
            SearchBar::new(&mut query)
                .expanded(expanded)
                .enabled(enabled)
                .show(ui)
        })
        .0
    };
    let disabled = show(0., true, false);
    assert!(!disabled.response.enabled());
    assert!(!disabled.response.has_focus());
    let focused = show(0.1, true, true);
    assert!(focused.response.has_focus());
    focused.response.surrender_focus();
    let blurred = show(0.2, true, true);
    assert!(!blurred.response.has_focus());
    show(0.3, false, true);
    assert!(show(0.9, false, true).clear.is_some());
    assert_eq!(query, "keep");
}

#[test]
fn ime_commit_enter_and_clear_activation_are_distinct() {
    let ctx = Context::default();
    let mut query = String::new();
    let mut show = |time, events| {
        frame(&ctx, time, events, |ui| {
            SearchBar::new(&mut query).expanded(true).show(ui)
        })
        .0
    };
    let focused = show(0., vec![]);
    assert!(focused.response.has_focus());
    let mut events = vec![
        Event::Ime(ImeEvent::Enabled),
        Event::Ime(ImeEvent::Preedit("拼".into())),
    ];
    events.extend(key(Key::Enter));
    assert!(!show(0.1, events).submitted);
    let mut events = vec![
        Event::Ime(ImeEvent::Commit("拼".into())),
        Event::Ime(ImeEvent::Disabled),
    ];
    events.extend(key(Key::Enter));
    assert!(!show(0.2, events).submitted);
    let submitted = show(0.3, key(Key::Enter));
    assert!(submitted.submitted);
    assert!(submitted.response.has_focus());
    let tab = show(0.4, key(Key::Tab));
    assert!(tab.clear.unwrap().has_focus());
    let cleared = show(0.5, key(Key::Enter));
    assert!(!cleared.submitted);
    assert!(cleared.response.changed());
    assert!(cleared.response.has_focus());
    assert!(query.is_empty());
}

#[test]
fn narrow_fields_keep_the_clear_action_and_zero_width_is_finite() {
    for width in [0., 16., 65., 71., 95., 144.] {
        let ctx = Context::default();
        let mut query = "keep".to_owned();
        let mut show = |events| {
            frame(&ctx, 0., events, |ui| {
                SearchBar::new(&mut query).width(width).show(ui)
            })
            .0
        };
        let r = show(vec![]);
        assert!(r.field_rect.is_finite());
        assert!(r.field_rect.width() >= 0.);
        if width < 24. {
            assert!(r.clear.is_none());
            continue;
        }
        let target = r.clear.unwrap().rect;
        assert!((target.size() - Vec2::splat(20.)).length() < 0.001);
        assert!(r.field_rect.contains_rect(target));
        let activated = show(click(target.center()));
        assert!(activated.response.changed());
        assert!(query.is_empty());
    }
}

#[test]
fn taller_fonts_outside_action_and_results_measure_independently() {
    let ctx = Context::default();
    let mut query = String::new();
    let mut action = Rect::NOTHING;
    let mut content = Rect::NOTHING;
    let (r, _) = frame(&ctx, 0., vec![], |ui| {
        ui.style_mut().animation_time = 0.;
        SearchBar::new(&mut query)
            .expanded(true)
            .text_style(TextStyle::new(52.))
            .inside_margin(vec2(8., 3.))
            .width(360.)
            .outside_end_action(70., |ui| action = ui.max_rect())
            .content(|ui| content = ui.allocate_space(vec2(ui.available_width(), 56.)).1)
            .show(ui)
    });
    assert!(r.field_rect.height() > SEARCH_HEIGHT);
    assert_eq!(r.field_rect.width(), 360. - 70. - 16.);
    assert_eq!(action.left() - r.field_rect.right(), 8.);
    // egui quantizes the allocated row to its 1/64-point layout grid.
    assert!((content.top() - r.field_rect.bottom() - 3.).abs() < 1. / 64.);
    assert_eq!(content.width(), 360.);
}

#[test]
fn optional_controls_never_reassign_the_next_search_bars_focus() {
    let ctx = Context::default();
    let mut second = String::new();
    let mut show = |expanded: bool, events| {
        frame(&ctx, if expanded { 0.2 } else { 0. }, events, |ui| {
            ui.style_mut().animation_time = 0.;
            let mut first = if expanded {
                "query".to_owned()
            } else {
                String::new()
            };
            let mut bar = SearchBar::new(&mut first).expanded(true);
            if expanded {
                bar = bar
                    .content(|ui| {
                        ui.label("Results");
                    })
                    .outside_end_action(50., |ui| {
                        ui.label("Cancel");
                    });
            }
            bar.show(ui);
            SearchBar::new(&mut second).show(ui)
        })
        .0
    };
    let before = show(false, vec![]);
    before.response.request_focus();
    let after = show(true, vec![Event::Text("x".into())]);
    assert_eq!(before.response.id, after.response.id);
    assert!(after.response.has_focus());
    assert_eq!(second, "x");
}

#[test]
fn local_state_expands_on_focus_and_browser_back_clears_after_the_fade() {
    let ctx = Context::default();
    let mut query = "Result".to_owned();
    let mut show = |time, events| {
        frame(&ctx, time, events, |ui| {
            SearchBar::new(&mut query)
                .inside_margin(Vec2::ZERO)
                .width(220.)
                .show(ui)
        })
        .0
    };
    let r = show(0., vec![]);
    assert_eq!(r.field_rect, r.response.rect);
    let r = show(0.1, click(r.field_rect.center()));
    assert_eq!(r.expanded_change, Some(true));
    assert!(r.expanded);
    let r = show(0.2, key(Key::BrowserBack));
    assert_eq!(r.expanded_change, Some(false));
    assert!(!r.expanded);
    assert!(r.response.has_focus());
    let r = show(0.52, vec![]);
    assert!(r.response.changed());
    assert!(!r.response.has_focus());
    assert!(query.is_empty());
}

#[test]
fn no_animation_keeps_the_focus_delay_and_reopening_cancels_a_stale_blur() {
    let ctx = Context::default();
    let mut query = String::new();
    let mut show = |time, expanded| {
        frame(&ctx, time, vec![], |ui| {
            ui.style_mut().animation_time = 0.;
            SearchBar::new(&mut query).expanded(expanded).show(ui)
        })
        .0
    };
    assert!(show(0., true).response.has_focus());
    assert!(show(0.01, false).response.has_focus());
    assert!(show(0.08, true).response.has_focus());
    assert!(show(0.15, true).response.has_focus());
    assert!(show(0.2, false).response.has_focus());
    assert!(!show(0.31, false).response.has_focus());
}
