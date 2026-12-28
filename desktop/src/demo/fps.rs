// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the Apache-2.0 utils/FPSMonitor.kt and FPSMonitor.skiko.kt.

use egui::{Align2, Color32, Context, Id, Order, Rect, Sense, Ui, Vec2, vec2};
use miuix::{Colors, geometry::fill_squircle, typography::TextStyles};
use std::collections::VecDeque;

#[cfg(test)]
mod tests;

const SECOND: u64 = 1_000_000_000;
const MIN_SAMPLES: usize = 30;
const MAX_SAMPLES: usize = 1200;
const REFRESH: u64 = SECOND / 2;
const WINDOW: u64 = 5 * SECOND;
const HISTORY: u64 = 30 * SECOND;

#[derive(Default)]
struct Collector {
    previous: Option<u64>,
    next_refresh: u64,
    samples: VecDeque<u64>,
    total: u64,
    sorted: Vec<u64>,
    history: VecDeque<(u64, u32)>,
    avg: u32,
    low: u32,
    reference: u32,
}

impl Collector {
    fn frame(&mut self, now: u64) {
        let Some(last) = self.previous.replace(now) else {
            return;
        };
        let delta = now.saturating_sub(last);
        if !(1..=SECOND / 2).contains(&delta) {
            return;
        }
        self.samples.push_back(delta);
        self.total += delta;
        while (self.total > WINDOW && self.samples.len() > MIN_SAMPLES)
            || self.samples.len() > MAX_SAMPLES
        {
            self.total -= self.samples.pop_front().unwrap();
        }
        let count = self.samples.len();
        if now < self.next_refresh || count < MIN_SAMPLES {
            return;
        }
        self.next_refresh = now + REFRESH;
        self.avg = (SECOND * count as u64 / self.total) as u32;
        self.sorted.clear();
        self.sorted.extend(self.samples.iter().copied());
        self.sorted.sort_unstable();
        let slow = (count / 100).max(1);
        let duration: u64 = self.sorted[count - slow..].iter().sum();
        self.low = (SECOND * slow as u64 / duration) as u32;
        self.history.push_back((now, self.avg));
        while self.history.len() > 120
            || self
                .history
                .front()
                .is_some_and(|(time, _)| now.saturating_sub(*time) > HISTORY)
        {
            self.history.pop_front();
        }
        self.reference = self.history.iter().map(|&(_, avg)| avg).max().unwrap_or(0);
    }
}

fn health(value: u32, reference: u32) -> Color32 {
    const GREEN: Color32 = Color32::from_rgb(0x36, 0xd1, 0x67);
    const YELLOW: Color32 = Color32::from_rgb(0xff, 0xb2, 0x1d);
    const RED: Color32 = Color32::from_rgb(0xff, 0x5b, 0x29);
    if value == 0 || reference == 0 {
        return Color32::GRAY;
    }
    let fraction = (value as f32 / reference as f32).min(1.);
    if fraction >= 0.75 {
        YELLOW.lerp_to_gamma(GREEN, (fraction - 0.75) * 4.)
    } else {
        RED.lerp_to_gamma(YELLOW, ((fraction - 0.5) * 4.).max(0.))
    }
}

#[derive(Default)]
pub(super) struct Monitor {
    stats: Collector,
    offset: Vec2,
    size: Vec2,
    colors: Option<[Color32; 2]>,
    last_frame: Option<u64>,
}

impl Monitor {
    pub(super) fn show(&mut self, ctx: &Context, visible: bool, top_inset: f32) {
        if !visible && self.last_frame.is_none() {
            return;
        }
        let id = Id::new("miuix.example.fps");
        let fade = if ctx.style().animation_time > 0. {
            0.22
        } else {
            0.
        };
        let alpha = ctx.animate_bool_with_time(id.with("visible"), visible, fade);
        if !visible && alpha <= 0. {
            *self = Self::default();
            return;
        }
        let frame = ctx.cumulative_frame_nr();
        let fresh = self.last_frame.replace(frame) != Some(frame);
        if visible && fresh {
            self.stats
                .frame(ctx.input(|i| (i.time * SECOND as f64).round() as u64));
        }
        if visible {
            ctx.request_repaint();
        }
        let mut bounds = ctx.screen_rect();
        bounds.min.y = (bounds.top() + top_inset).min(bounds.bottom());
        if !bounds.is_positive() {
            return;
        }
        let ppp = ctx.pixels_per_point();
        self.clamp(bounds, ppp);
        let pos = bounds.center_top() + self.offset.round() / ppp;
        egui::Area::new(id)
            .order(Order::Foreground)
            .pivot(Align2::CENTER_TOP)
            .fixed_pos(pos)
            .default_size(self.size)
            .constrain_to(bounds)
            .fade_in(false)
            .show(ctx, |ui| {
                ui.multiply_opacity(alpha);
                let response = self.pill(ui, fresh);
                if (self.size - response.rect.size()).length() > 0.01 {
                    self.size = response.rect.size();
                    ui.ctx().request_discard("FPS pill resized");
                }
                if fresh && visible && response.dragged() {
                    self.offset += response.drag_delta() * ppp;
                }
                self.clamp(bounds, ppp);
            });
    }

    // Kotlin stores a physical offset relative to the parent's top center.
    fn clamp(&mut self, bounds: Rect, ppp: f32) {
        let remaining = ((bounds.size() - self.size) * ppp).max(Vec2::ZERO);
        self.offset.x = self.offset.x.clamp(-remaining.x * 0.5, remaining.x * 0.5);
        self.offset.y = self.offset.y.clamp(0., remaining.y);
    }

    fn pill(&mut self, ui: &mut Ui, fresh: bool) -> egui::Response {
        let scheme = Colors::of(ui);
        let secondary = scheme.on_surface_secondary;
        let stats = &self.stats;
        let target = [
            health(stats.avg, stats.reference),
            health(stats.low, stats.reference),
        ];
        let colors = self.colors.get_or_insert(target);
        if fresh {
            let blend = if ui.style().animation_time > 0. {
                1. - (-16. * ui.input(|i| i.stable_dt)).exp()
            } else {
                1.
            };
            for (color, target) in colors.iter_mut().zip(target) {
                let next = color.lerp_to_gamma(target, blend);
                *color = if *color == next { target } else { next };
            }
        }
        let style = TextStyles::default().body2;
        let px = |value: f32| (value * ui.pixels_per_point()).round() / ui.pixels_per_point();
        let pad = vec2(px(10.), px(4.));
        let mut runs = Vec::with_capacity(5);
        let mut width = 0.;
        let mut height = style.line_height_for(ui);
        let mut add = |text: &str, color, gap| {
            width += px(gap);
            let galley = style.layout_galley(ui, text, color, f32::INFINITY);
            height = height.max(galley.size().y);
            let x = width;
            width += px(galley.size().x);
            runs.push((x, galley));
        };
        if stats.avg == 0 {
            add("--", secondary, 0.);
        } else {
            add("AVG ", secondary, 0.);
            add(&stats.avg.to_string(), colors[0], 0.);
            add("·", secondary, 6.);
            add("LOW ", secondary, 6.);
            add(&stats.low.to_string(), colors[1], 0.);
        }
        // Click-and-drag keeps a horizontal touch from also swiping the pager.
        let (rect, response) =
            ui.allocate_exact_size(vec2(width, height) + pad * 2., Sense::click_and_drag());
        fill_squircle(
            ui.painter(),
            rect,
            12.,
            scheme
                .surface_container_high
                .to_opaque()
                .gamma_multiply(0.5),
        );
        for (x, galley) in runs {
            let origin = rect.min + pad + vec2(x, (height - galley.size().y) * 0.5);
            ui.painter()
                .galley(origin + style.galley_offset(ui, &galley), galley, secondary);
        }
        response
    }
}
