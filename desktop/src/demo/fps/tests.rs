// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::demo::Demo;
use egui::{Event, FullOutput, PointerButton, Pos2, RawInput, Shape};

#[test]
fn sample_cap_refresh_and_idle_gaps_match_the_skiko_collector() {
    let mut stats = Collector::default();
    let mut time = SECOND;
    stats.frame(time);
    for _ in 0..29 {
        time += 10_000_000;
        stats.frame(time);
    }
    assert_eq!(stats.avg, 0);
    time += 35_000_000;
    stats.frame(time);
    assert_eq!((stats.avg, stats.low), (92, 28));
    stats.frame(time);
    time += 2 * SECOND;
    stats.frame(time);
    assert_eq!(stats.samples.len(), 30);
    for _ in 0..1600 {
        time += 2_000_000;
        stats.frame(time);
    }
    assert_eq!(stats.samples.len(), MAX_SAMPLES);
    assert_eq!((stats.avg, stats.low, stats.reference), (500, 500, 500));
    for _ in 0..150 {
        time += 250_000_000;
        stats.frame(time);
    }
    assert_eq!(stats.samples.len(), MIN_SAMPLES);
    assert_eq!((stats.avg, stats.low, stats.reference), (4, 4, 4));
}

#[test]
fn low_averages_the_slowest_one_percent_and_health_uses_the_recent_peak() {
    let mut stats = Collector::default();
    let mut time = 0;
    stats.frame(time);
    for i in 0..200 {
        time += match i {
            14 => 20_000_000,
            45 => 40_000_000,
            _ => 10_000_000,
        };
        if i == 199 {
            stats.next_refresh = time;
        }
        stats.frame(time);
    }
    assert_eq!((stats.avg, stats.low), (98, 33));
    assert_eq!(health(0, 0), Color32::GRAY);
    assert_eq!(health(30, 60), Color32::from_rgb(255, 91, 41));
    assert_eq!(health(45, 60), Color32::from_rgb(255, 178, 29));
    assert_eq!(health(60, 60), Color32::from_rgb(54, 209, 103));
}

fn pointer(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Default::default(),
    }
}

fn label(out: &FullOutput, text: &str) -> Option<Pos2> {
    out.shapes.iter().rev().find_map(|s| {
        if let Shape::Text(t) = &s.shape
            && t.galley.text().trim() == text
        {
            return Some(t.visual_bounding_rect().center());
        }
        None
    })
}

#[test]
fn drag_is_clamped_on_resize_and_disabling_restarts_the_sample_window() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut monitor = Monitor::default();
    let mut now = 0.;
    let mut frame = |size: Vec2, visible, events| {
        now += 0.01;
        ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                time: Some(now),
                events,
                ..Default::default()
            },
            |ctx| monitor.show(ctx, visible, 30.),
        )
    };
    let size = vec2(480., 640.);
    for _ in 0..34 {
        frame(size, true, vec![]);
    }
    let out = frame(size, true, vec![]);
    let avg = label(&out, "AVG").unwrap();
    let low = label(&out, "LOW").unwrap();
    assert!(low.x > avg.x && avg.y > 30.);
    frame(
        size,
        true,
        vec![Event::PointerMoved(avg), pointer(avg, true)],
    );
    let pos = avg + vec2(126., 410.);
    frame(size, true, vec![Event::PointerMoved(pos)]);
    let out = frame(size, true, vec![pointer(pos, false)]);
    let moved = label(&out, "AVG").unwrap();
    assert!(
        moved.x > avg.x + 90. && moved.y > avg.y + 380.,
        "{avg:?} {moved:?}"
    );
    let small = vec2(200., 160.);
    let out = frame(small, true, vec![]);
    let low = label(&out, "LOW").unwrap();
    assert!(low.x < small.x && low.y < small.y && low.y >= 30.);
    frame(size, false, vec![]);
    let out = frame(size, true, vec![]);
    assert!(label(&out, "--").is_some());
    assert_eq!(monitor.offset, Vec2::ZERO);
    assert!(monitor.stats.samples.is_empty());
}

#[test]
fn monitor_stays_above_a_pushed_destination_and_counts_each_frame_once() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut demo = Demo::new(0, false, false);
    demo.settings.fps = true;
    demo.routes.open("Slider").unwrap();
    let mut out = FullOutput::default();
    for index in 0..35 {
        out = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 860.))),
                time: Some(0.01 * index as f64),
                ..Default::default()
            },
            |ctx| demo.show(ctx),
        );
    }
    assert_eq!(demo.fps.stats.samples.len(), 34);
    assert!(label(&out, "Slider").is_some());
    assert!(label(&out, "AVG").is_some() && label(&out, "LOW").is_some());
}
