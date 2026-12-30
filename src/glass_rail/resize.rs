// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//
// Rust adaptation of the Apache-2.0 GlassNavigationRail.kt.

//! The collapsed geometry can change independently of the expansion flight.
//! Compose animates the panel in dp, but each measured slot and its inner
//! content box in physical pixels. Interaction widths are always the targets.

use super::{CONTENT_PADDING, LABEL_INSETS, LABEL_START, easing};

const DURATION: f64 = 0.30;

#[derive(Clone, Copy, Default)]
struct Tween {
    from: f32,
    target: f32,
    since: f64,
}

impl Tween {
    fn sample(self, now: f64) -> f32 {
        if self.from == self.target || now >= self.since + DURATION {
            return self.target;
        }
        let t = ((now - self.since) / DURATION).max(0.) as f32;
        egui::lerp(self.from..=self.target, easing(t))
    }

    fn set(&mut self, target: f32, now: f64, animate: bool) -> bool {
        if !animate {
            self.from = target;
            self.target = target;
            return false;
        }
        if self.target == target {
            return false;
        }
        self.from = self.sample(now);
        self.target = target;
        self.since = now;
        self.from != target
    }
}

#[derive(Clone, Default)]
struct Row {
    start: Tween,
    width: Tween,
    source_start: Tween,
    source_width: Tween,
    clipped: bool,
}

#[derive(Clone, Default)]
pub(super) struct Capsule {
    start: Tween,
    width: Tween,
    rows: Vec<Row>,
    until: Option<f64>,
    scale: f32,
    native: bool,
}

impl Capsule {
    fn px(&self, value: f32) -> f32 {
        if self.native { value.round() } else { value }
    }

    pub(super) fn moving(&self, now: f64) -> bool {
        self.until.is_some_and(|end| now < end)
    }

    pub(super) fn target(&self) -> (f32, f32) {
        (self.start.target, self.width.target)
    }

    pub(super) fn panel(&self, now: f64) -> (f32, f32) {
        (self.start.sample(now), self.width.sample(now))
    }

    pub(super) fn slot(&self, i: usize, now: f64) -> (f32, f32) {
        let row = &self.rows[i];
        (
            row.start.sample(now) / self.scale,
            row.width.sample(now) / self.scale,
        )
    }

    pub(super) fn label(&self, i: usize, item: f32, t: f32, now: f64) -> (f32, f32, f32) {
        let row = &self.rows[i];
        let pad = self.px(CONTENT_PADDING * self.scale);
        let column = self.px((LABEL_START - CONTENT_PADDING) * self.scale);
        let lead = row.source_start.sample(now) - row.start.sample(now) + pad + column;
        let width = egui::lerp(row.source_width.sample(now)..=item * self.scale, t);
        let mut min = self.px((item - LABEL_INSETS) * self.scale);
        if row.clipped {
            min = min.min(row.width.target);
        }
        // Text may measure against a wider minimum to avoid premature
        // ellipsis, but its wrapper still reports the current row constraint.
        let available = (self.px(width) - pad * 2. - column).max(0.);
        (
            lead / self.scale,
            (available.max(min) / self.scale).max(1.),
            available / self.scale,
        )
    }

    pub(super) fn update(
        &mut self,
        (start, width): (f32, f32),
        slots: &[f32],
        labels: &[f32],
        (scale, native): (f32, bool),
        now: f64,
        animate: bool,
    ) {
        self.scale = scale;
        self.native = native;
        let animate = animate && !self.rows.is_empty();
        let mut changed = self.start.set(start, now, animate);
        changed |= self.width.set(width, now, animate);
        let old_count = self.rows.len();
        if labels.len() < old_count {
            self.rows.truncate(labels.len());
            self.rows.shrink_to_fit();
        }
        self.rows.resize_with(labels.len(), Row::default);
        let pad = self.px(CONTENT_PADDING * scale);
        let lead = pad + self.px((LABEL_START - CONTENT_PADDING) * scale);
        for (i, &label) in labels.iter().enumerate() {
            let start = self.px(slots[i] * scale);
            let width = self.px((slots[i + 1] - slots[i]) * scale);
            let label = self.px(label * scale);
            let source = label.min(width);
            let source_start = start + self.px((width - source) * 0.5) - lead;
            let animate = animate && i < old_count;
            let row = &mut self.rows[i];
            row.clipped = label > width;
            changed |= row.start.set(start, now, animate);
            changed |= row.width.set(width, now, animate);
            changed |= row.source_start.set(source_start, now, animate);
            changed |= row.source_width.set(lead + source + pad, now, animate);
        }
        if !animate {
            self.until = None;
        } else if changed {
            self.until = Some(now + DURATION);
        }
    }
}
