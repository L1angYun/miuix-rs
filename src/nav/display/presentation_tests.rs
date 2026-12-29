// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::nav::{NavExpandFrame, NavExpansion, NavSourceShape};
use egui::{CentralPanel, Frame, RawInput, pos2};

fn viewport() -> Rect {
    Rect::from_min_size(Pos2::ZERO, vec2(400., 600.))
}

fn run(ctx: &Context, time: f64, events: Vec<Event>, mut draw: impl FnMut(&mut Ui)) {
    let _ = ctx.run(
        RawInput {
            screen_rect: Some(viewport()),
            time: Some(time),
            events,
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default()
                .frame(Frame::NONE)
                .show(ctx, |ui| draw(ui));
        },
    );
}

fn trigger(ui: &mut Ui) -> NavTransitionSource {
    let bounds = Rect::from_min_size(pos2(30., 100.), vec2(120., 50.));
    NavTransitionSource::capture(ui, NavSourceShape::Circle, Color32::RED, |ui| {
        ui.painter().rect_filled(bounds, 10., Color32::RED);
        ui.interact(bounds, Id::new("item"), Sense::click())
    })
    .1
}

#[test]
fn expansion_below_a_modal_keeps_its_covered_boundary_stationary() {
    let ctx = Context::default();
    let mut display = NavDisplay::new("modal-over-expansion");
    display.entry_transition = Some(|key| match key {
        1 => Some(NavTransition::Expansion.into()),
        2 => Some(NavTransition::Modal.into()),
        _ => None,
    });
    let mut host = NavExpansionHost::new(|_, _, _, _| {}, true);
    let mut nav = NavController::new(0);
    let mut draw = |time, target| {
        let mut pages = Vec::new();
        run(&ctx, time, vec![], |ui| {
            pages.clear();
            display.show_with_expansion(ui, &mut nav, Color32::WHITE, &mut host, |ui, key, nav| {
                pages.push((*key, ui.max_rect().min, ui.opacity(), ui.is_enabled()));
                if *key == 0 {
                    let source = trigger(ui);
                    if target == Some(1) && ui.is_enabled() {
                        nav.push(1);
                        return Some(source);
                    }
                } else if *key == 1 && target == Some(2) && ui.is_enabled() {
                    nav.push(2);
                } else if *key == 2 && target == Some(0) && ui.is_enabled() {
                    assert!(nav.pop());
                }
                None
            });
        });
        pages
    };
    draw(0., Some(1));
    draw(0.01, None);
    draw(0.6, Some(2));
    draw(0.61, None);
    let opening = draw(0.71, None);
    let settled = draw(1.2, Some(0));
    draw(1.21, None);
    let closing = draw(1.31, None);
    for pages in [&opening, &settled, &closing] {
        assert_eq!(pages.len(), 3);
        assert_eq!(pages[0], (0, Pos2::ZERO, 1., false));
        assert_eq!(pages[1].1, Pos2::ZERO);
        assert_eq!(pages[1].2, 1.);
        assert_eq!(pages[2].1.x, 0.);
    }
    assert!(opening[2].1.y > 0. && closing[2].1.y > 0.);
    assert!(settled[2].3 && closing[1].3 && !closing[2].3);
}

#[test]
fn leaving_modal_passes_presses_to_the_new_top_without_reclaiming_focus() {
    let ctx = Context::default();
    let mut display = NavDisplay::new("modal-input");
    display.transition = Some(NavTransition::Modal.into());
    let mut nav = NavController {
        back_stack: vec![0_usize, 1, 2],
    };
    let mut draw = |time, pop, click| {
        if pop {
            assert!(nav.pop());
        }
        let events = if click {
            [true, false]
                .map(|pressed| Event::PointerButton {
                    pos: pos2(70., 490.),
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                })
                .to_vec()
        } else {
            vec![]
        };
        let mut hits = [false; 3];
        run(&ctx, time, events, |ui| {
            display.show(ui, &mut nav, Color32::WHITE, |ui, key, _| {
                let hit = ui.interact(ui.max_rect(), Id::new(("page", *key)), Sense::click());
                // A covered page can request focus even after ui.disable().
                hit.request_focus();
                hits[*key] |= hit.clicked();
            });
        });
        hits
    };
    draw(0., false, false);
    assert_eq!(draw(0.1, false, true), [false, false, true]);
    assert_eq!(
        ctx.memory(|m| m.focused()),
        Some(Id::new(("page", 2_usize)))
    );
    draw(0.2, true, false);
    assert_eq!(draw(0.27, false, true), [false, true, false]);
    assert_eq!(
        ctx.memory(|m| m.focused()),
        Some(Id::new(("page", 1_usize)))
    );
}

#[test]
fn changing_a_nested_stack_preserves_focus_in_a_sibling() {
    let ctx = Context::default();
    let mut display = NavDisplay::new("nested");
    let mut nav = NavController::new(0);
    let sibling = Id::new("search");
    for step in 0..3 {
        if step == 1 {
            nav.push(1);
        }
        run(&ctx, step as f64 * 0.1, vec![], |ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(120., 40.), Sense::hover());
            let field = ui.interact(rect, sibling, Sense::click());
            if step == 0 {
                field.request_focus();
            }
            display.show(ui, &mut nav, Color32::WHITE, |ui, _, _| {
                if !ui.is_enabled() {
                    ui.interact(ui.max_rect(), Id::new("covered"), Sense::click())
                        .request_focus();
                }
            });
        });
        assert_eq!(ctx.memory(|m| m.focused()), Some(sibling));
    }
}

#[test]
fn a_partial_ancestor_clip_reaches_page_content_in_local_coordinates() {
    run(&Context::default(), 0., vec![], |ui| {
        let source = trigger(ui);
        let bounds = source.bounds.full;
        let frame = NavExpandFrame::resolve(viewport(), bounds, bounds, 0.25, 12., 0.).unwrap();
        let clip = frame.bounds.shrink(10.);
        ui.set_clip_rect(clip);
        let effect = NavExpansion {
            source: &source,
            frame,
            squircle: true,
            filter: |_, _, _, _| {},
        };
        let layer = NavLayer::new(&1, Id::new("expanded"), 1);
        let painted = effect
            .show(&layer, ui, Color32::WHITE, |page| {
                frame.page_transform() * page.clip_rect()
            })
            .unwrap();
        assert!(painted.min.distance(clip.min) < 0.001);
        assert!(painted.max.distance(clip.max) < 0.001);
    });
}

#[test]
fn a_clipped_display_accepts_only_visible_starts_but_uses_full_page_travel() {
    for (x, progress) in [(100., 0.), (180., 0.25)] {
        let ctx = Context::default();
        let mut display = NavDisplay::new("partial");
        let mut nav = NavController {
            back_stack: vec![0, 1],
        };
        let down = Event::PointerButton {
            pos: pos2(x, 100.),
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        };
        // Only the right 240 points are exposed. Moving 108 points past
        // DOWN consumes 8 points of slop and a quarter of the full width.
        for (time, event) in [(0., down), (0.1, Event::PointerMoved(pos2(x + 108., 100.)))] {
            run(&ctx, time, vec![event], |ui| {
                let mut clip = viewport();
                clip.min.x = 160.;
                ui.set_clip_rect(clip);
                display.show(ui, &mut nav, Color32::WHITE, |_, _, _| {});
            });
        }
        assert_eq!(display.driver().progress(), progress);
    }
}
