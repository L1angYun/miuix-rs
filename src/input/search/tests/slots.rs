// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn content_uses_the_logical_edges_and_owns_its_clicks() {
    for rtl in [false, true] {
        let ctx = Context::default();
        let mut query = "查找".to_owned();
        let mut show = |time, events, enabled| {
            let mut start = Rect::NOTHING;
            let mut end = Rect::NOTHING;
            let mut clicked = false;
            let (bar, _) = frame(&ctx, time, events, |ui| {
                let layout = if rtl {
                    Layout::right_to_left(Align::Min)
                } else {
                    Layout::left_to_right(Align::Min)
                };
                ui.with_layout(layout, |ui| {
                    SearchBar::new(&mut query)
                        .width(320.)
                        .enabled(enabled)
                        .leading_content_sized(vec2(36., 52.), |ui| start = ui.max_rect())
                        .trailing_content_sized(vec2(76., 20.), |ui| {
                            end = ui.max_rect();
                            assert_eq!(ui.is_enabled(), enabled);
                            clicked = ui
                                .interact(end, ui.id().with("voice"), Sense::click())
                                .clicked();
                        })
                        .show(ui)
                })
                .inner
            });
            (bar, start, end, clicked)
        };
        let (bar, start, end, _) = show(0., vec![], true);
        assert_eq!(bar.field_rect.height(), 52.);
        assert!(bar.field_rect.contains_rect(start) && bar.field_rect.contains_rect(end));
        assert_eq!((start.width(), end.width()), (36., 76.));
        assert_eq!(start.center().x > end.center().x, rtl);
        assert!(bar.clear.is_none());
        let (action, _, _, clicked) = show(0.1, click(end.center()), true);
        assert!(clicked);
        assert!(!action.response.has_focus() && !action.response.changed());
        assert_eq!(action.expanded_change, None);
        let (disabled, _, _, clicked) = show(0.2, click(end.center()), false);
        assert!(!clicked && !disabled.response.enabled());
        assert_eq!(query, "查找");
    }
}

#[test]
fn replacing_actions_keeps_the_editor_and_ime_and_restores_default_clear() {
    let ctx = Context::default();
    let mut query = String::new();
    let mut show = |time, events, mode| {
        frame(&ctx, time, events, |ui| {
            let field = SearchBar::new(&mut query).expanded(true);
            match mode {
                0 => field
                    .leading_icon(Symbol::Close)
                    .trailing_icon(Symbol::Search),
                1 => field
                    .leading_content(|ui| {
                        ui.label("查");
                    })
                    .trailing_content(|ui| {
                        ui.label("读");
                    }),
                _ => field,
            }
            .show(ui)
        })
    };
    let (open, _) = show(0., vec![], 0);
    let (mark, out) = show(0.1, vec![Event::Ime(ImeEvent::Preedit("ni".into()))], 1);
    assert_eq!(open.response.id, mark.response.id);
    assert!(mark.clear.is_none() && !mark.response.changed());
    assert!(ink(&out, "ni").is_some() && out.platform_output.ime.is_some());
    let (committed, _) = show(0.2, vec![Event::Ime(ImeEvent::Commit("你".into()))], 0);
    assert!(committed.response.changed() && committed.response.has_focus());
    assert!(committed.clear.is_none());
    let (ready, _) = show(0.3, vec![], 2);
    let (cleared, _) = show(0.4, click(ready.clear.unwrap().rect.center()), 2);
    assert!(cleared.response.changed() && !cleared.response.has_focus());
    assert!(query.is_empty());
}

#[test]
fn custom_slots_are_clipped_and_cannot_overlap_in_a_narrow_capsule() {
    for width in [0., 16., 48., 92., 130.] {
        let ctx = Context::default();
        let mut query = "字".to_owned();
        let mut first = Rect::NOTHING;
        let mut last = Rect::NOTHING;
        let (bar, _) = frame(&ctx, 0., vec![], |ui| {
            SearchBar::new(&mut query)
                .width(width)
                .leading_content(|ui| first = ui.clip_rect())
                .trailing_content_sized(vec2(88., 20.), |ui| last = ui.clip_rect())
                .show(ui)
        });
        assert!(bar.clear.is_none() && bar.field_rect.is_finite());
        if bar.field_rect.is_positive() {
            assert!(bar.field_rect.contains_rect(first) && bar.field_rect.contains_rect(last));
            assert!(first.right() <= last.left());
        }
    }
}

#[test]
fn results_reveal_the_last_row_first_and_keep_hit_targets_inside_the_clip() {
    let ctx = Context::default();
    let mut query = String::new();
    let mut show = |time, expanded, count| {
        let mut clip = Rect::NOTHING;
        let mut rows = Vec::new();
        let _ = frame(&ctx, time, vec![], |ui| {
            SearchBar::new(&mut query)
                .inside_margin(Vec2::ZERO)
                .expanded(expanded)
                .content(|ui| {
                    clip = ui.clip_rect();
                    ui.spacing_mut().item_spacing.y = 0.;
                    rows.clear();
                    for _ in 0..count {
                        rows.push(ui.allocate_exact_size(vec2(120., 56.), Sense::click()).1);
                    }
                })
                .show(ui)
        });
        (clip, rows)
    };
    let progress = |ms: f32| 1. - (1. + 0.02 * ms) * (-0.02 * ms).exp();
    let close = |a: f32, b: f32| assert!((a - b).abs() <= egui::emath::GUI_ROUNDING);
    show(0., false, 4);
    show(0.1, true, 4);
    show(0.1 + 1. / 60., true, 4);
    let (early, rows) = show(0.1 + 2. / 60., true, 4);
    close(early.height(), 224. * progress(33.));
    close(rows[3].rect.bottom(), early.bottom());
    assert!(rows[..3].iter().all(|r| !r.interact_rect.is_positive()));
    assert!(rows[3].interact_rect.is_positive());
    close(rows[3].interact_rect.top(), early.top());

    let (middle, rows) = show(0.1 + 8. / 60., true, 4);
    close(middle.top(), early.top());
    close(middle.height(), 224. * progress(133.));
    close(rows[3].rect.bottom(), middle.bottom());
    assert!(!rows[0].interact_rect.is_positive());
    assert!(rows[1..].iter().all(|r| r.interact_rect.is_positive()));

    // A changed row count must be aligned on the same displayed frame.
    let (resized, rows) = show(0.25, true, 2);
    close(resized.height(), 112. * progress(150.));
    close(rows[1].rect.bottom(), resized.bottom());
    show(1., true, 2);
    show(1.1, false, 2);
    let (closing, rows) = show(1.2, false, 2);
    close(closing.top(), early.top());
    close(rows[1].rect.bottom(), closing.bottom());
    assert!(rows.iter().all(|r| !r.enabled()));
}
