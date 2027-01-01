// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from NavStateRestorationTest.kt (Apache-2.0).

use super::*;
use crate::nav::NavPhase;
use egui::{CentralPanel, Context, RawInput};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Route {
    Home,
    Detail(u32),
    Profile(String),
}

fn encode(rows: &[NavSavedPage<&Route, &u32>]) -> Result<String, &'static str> {
    let mut result = Vec::new();
    for &(visit, key, count) in rows {
        let route = match key {
            Route::Home => "home".into(),
            Route::Detail(id) => format!("detail/{id}"),
            Route::Profile(name) => format!("profile/{name}"),
        };
        let count = count.map(u32::to_string).unwrap_or_default();
        result.push(format!("{visit}:{route}:{count}"));
    }
    Ok(result.join(","))
}

fn decode(text: &str) -> Result<Vec<NavSavedPage<Route, u32>>, &'static str> {
    text.split_terminator(',')
        .map(|row| {
            let (visit, rest) = row.split_once(':').ok_or("missing visit")?;
            let (key, count) = rest.split_once(':').ok_or("missing state")?;
            let route = if key == "home" {
                Route::Home
            } else if let Some(id) = key.strip_prefix("detail/") {
                Route::Detail(id.parse().map_err(|_| "bad detail")?)
            } else if let Some(name) = key.strip_prefix("profile/") {
                Route::Profile(name.into())
            } else {
                return Err("bad route");
            };
            let count = if count.is_empty() {
                None
            } else {
                Some(count.parse().map_err(|_| "bad state")?)
            };
            Ok((visit.parse().map_err(|_| "bad visit")?, route, count))
        })
        .collect()
}

struct Host {
    ctx: Context,
    nav: NavController<Route>,
    display: NavDisplay<Route>,
    states: NavPageStates<u32>,
    created: usize,
}

impl Host {
    fn new(salt: &str) -> Self {
        Self {
            ctx: Context::default(),
            nav: NavController::new(Route::Home),
            display: NavDisplay::new(salt),
            states: NavPageStates::default(),
            created: 0,
        }
    }

    fn frame(&mut self, time: f64, increment: u32) -> Option<u32> {
        let mut top = None;
        let _ = self.ctx.run(
            RawInput {
                time: Some(time),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    self.display.show_with_page_states(
                        ui,
                        &mut self.nav,
                        Color32::WHITE,
                        &mut self.states,
                        |_| {
                            self.created += 1;
                            0
                        },
                        |_, page, state, nav| {
                            if top.is_none() && page.scope.index + 1 == nav.back_stack.len() {
                                *state += increment;
                                top = Some(*state);
                            }
                        },
                    );
                });
            },
        );
        top
    }

    fn save(&mut self) -> String {
        self.states
            .try_save_with(&self.display, &self.nav, encode)
            .unwrap()
    }

    fn restore(&mut self, text: &str) -> Result<(), NavPageStateError<&'static str>> {
        self.states
            .try_restore_with(&mut self.display, &mut self.nav, text, decode)
    }
}

#[test]
fn fresh_context_restores_visible_covered_and_culled_mixed_routes() {
    let saved = {
        let mut h = Host::new("original");
        assert_eq!(h.frame(0., 1), Some(1));
        h.nav.push(Route::Detail(42));
        h.frame(0.1, 0);
        assert_eq!(h.frame(1., 1), Some(1));
        h.nav.push(Route::Profile("yu".into()));
        h.frame(1.1, 0);
        assert_eq!(h.frame(2., 1), Some(1));
        h.save()
    };
    let mut h = Host::new("fresh");
    h.restore(&saved).unwrap();
    assert_eq!(h.display.driver().phase(), NavPhase::Idle);
    assert_eq!(h.nav.current(), Some(&Route::Profile("yu".into())));
    assert_eq!(h.frame(0., 0), Some(1));
    assert_eq!(h.save(), saved);
    for (time, route) in [(1., Route::Detail(42)), (2., Route::Home)] {
        assert!(h.nav.pop());
        h.frame(time - 0.9, 0);
        assert_eq!(h.nav.current(), Some(&route));
        assert_eq!(h.frame(time, 0), Some(1));
    }
    assert_eq!(h.created, 0);
}

#[test]
fn pop_keeps_state_for_revival_but_never_serializes_a_leaving_page() {
    let mut h = Host::new("revive");
    h.nav.push(Route::Detail(42));
    assert_eq!(h.frame(0., 7), Some(7));
    let old = h.display.current_id().unwrap();
    let saved = h.save();
    assert!(h.nav.pop());
    assert_eq!(
        h.states.try_save_with(&h.display, &h.nav, |_| {
            panic!("pending stack edit should not invoke the codec")
        }),
        Err(NavPageStateError::<()>::PendingChange)
    );
    h.frame(0.1, 0);
    h.frame(0.164, 0);
    assert_eq!(h.states.get(old), Some(&7));
    let mut detail_saves = 0;
    let mut count = |rows: &[NavSavedPage<&Route, &u32>]| {
        detail_saves += rows
            .iter()
            .filter(|row| *row.1 == Route::Detail(42))
            .count();
        encode(rows)
    };
    h.states
        .try_save_with(&h.display, &h.nav, &mut count)
        .unwrap();
    h.nav.push(Route::Detail(42));
    h.frame(0.165, 0);
    assert_eq!(h.frame(1., 0), Some(7));
    assert_eq!(h.save(), saved);
    assert!(h.nav.pop());
    h.frame(1.1, 0);
    h.frame(2., 0);
    assert_eq!(h.states.get(old), None);
    h.states
        .try_save_with(&h.display, &h.nav, &mut count)
        .unwrap();
    assert_eq!(detail_saves, 0);
    h.nav.push(Route::Detail(42));
    h.frame(2.1, 0);
    assert_eq!(h.frame(3., 0), Some(0));
}

#[test]
fn duplicate_routes_keep_distinct_visits_and_uninitialized_slots() {
    let mut h = Host::new("duplicate");
    let saved = "7:home:,5:detail/42:11,1:detail/42:22";
    h.restore(saved).unwrap();
    assert_eq!(h.save(), saved);
    assert_eq!(h.frame(0., 0), Some(22));
    assert!(h.nav.pop());
    h.frame(0.1, 0);
    assert_eq!(h.frame(1., 0), Some(11));
    h.nav.push(Route::Detail(42));
    h.frame(1.1, 0);
    assert_eq!(h.frame(2., 3), Some(3));
    let rows = decode(&h.save()).unwrap();
    assert_eq!(rows[0], (7, Route::Home, Some(0)));
    assert_eq!(rows[1], (5, Route::Detail(42), Some(11)));
    assert!(![1, 5, 7].contains(&rows[2].0));
    assert_eq!(rows[2].2, Some(3));
}

#[test]
fn invalid_rows_cannot_partially_replace_a_live_stack_or_cancel_its_gesture() {
    let mut h = Host::new("validate");
    h.nav.push(Route::Detail(42));
    h.frame(0., 8);
    let old = h.display.current_id().unwrap();
    let session = h
        .display
        .begin_predictive_back_session(&h.ctx, &h.nav)
        .unwrap();
    let saved = h.save();
    for (input, error) in [
        (
            "1:home:4,1:detail/4:9",
            NavPageStateError::DuplicateVisit(1),
        ),
        (
            "1:home:4,2:detail/4:broken",
            NavPageStateError::Codec("bad state"),
        ),
        ("1:home:4,2:other:9", NavPageStateError::Codec("bad route")),
    ] {
        assert_eq!(h.restore(input), Err(error));
        assert!(session.is_active(&h.display));
        assert_eq!(h.display.current_id(), Some(old));
        assert_eq!(h.save(), saved);
    }
    h.restore(&saved).unwrap();
    assert!(!session.is_active(&h.display));
    assert_ne!(h.display.current_id(), Some(old));
    assert_eq!(h.states.get(old), None);
    assert_eq!(h.frame(0.1, 0), Some(8));
}
