// SPDX-License-Identifier: GPL-3.0-only

use super::Segment;
use egui::{Id, Ui};

/// Distances in logical points from the start of the path, also in RTL.
#[derive(Clone, Copy, Debug, Default)]
pub struct BreadcrumbBarState {
    offset: f32,
    max: f32,
    request: Option<(Option<usize>, usize)>,
    settled: Option<usize>,
    animation: Option<Center>,
    scroll_requested: bool,
    pull: f32,
}

#[derive(Clone, Copy, Debug)]
struct Center {
    index: usize,
    from: f32,
    start: f64,
}

impl BreadcrumbBarState {
    pub fn offset(&self) -> f32 {
        self.offset
    }
    pub fn max_offset(&self) -> f32 {
        self.max
    }

    /// An explicit scroll cancels any in-flight centering animation.
    /// Use a negative highlight index to opt out of initial centering.
    pub fn scroll_to(&mut self, offset: f32) {
        if offset.is_finite() {
            self.offset = offset.max(0.);
            self.scroll_requested = true;
            self.animation = None;
            self.pull = 0.;
        }
    }

    pub(super) fn prepare(
        &mut self,
        ui: &Ui,
        items: &[Segment],
        width: f32,
        highlight: Option<usize>,
        focus: Option<usize>,
    ) -> bool {
        self.max = (items.last().map_or(0., |s| s.end) - width).max(0.);
        self.offset = self.offset.min(self.max);
        let now = ui.input(|i| i.time);
        let request = (highlight, items.len());
        let changed = self.request != Some(request);
        self.request = Some(request);
        let center = |s: &Segment| ((s.start + s.end - width) * 0.5).clamp(0., self.max);
        if changed {
            self.animation = None;
            if let Some(index) = highlight {
                let item = &items[index];
                if self.settled.is_some_and(|old| old != index) && ui.style().animation_time > 0. {
                    // LazyListState moves an offscreen item into the viewport
                    // before animating its remaining distance to the center.
                    if item.end <= self.offset || item.start >= self.offset + width {
                        self.offset = item.start.min(self.max);
                    }
                    self.animation = Some(Center {
                        index,
                        from: self.offset,
                        start: now,
                    });
                } else {
                    self.offset = center(item);
                    self.settled = Some(index);
                }
            }
        }
        if let Some(index) = focus {
            self.animation = None;
            self.offset = center(&items[index]);
        }
        if let Some(animation) = self.animation {
            let target = center(&items[animation.index]);
            let t = 1500_f32.sqrt() * (now - animation.start).max(0.) as f32;
            let delta = (animation.from - target) * (1. + t) * (-t).exp();
            if ui.style().animation_time <= 0. || delta.abs() * ui.pixels_per_point() < 0.5 {
                self.offset = target;
                self.animation = None;
                self.settled = Some(animation.index);
            } else {
                self.offset = (target + delta).clamp(0., self.max);
                ui.ctx().request_repaint();
            }
        }
        let recentered = std::mem::take(&mut self.scroll_requested)
            || (changed && highlight.is_some())
            || focus.is_some();
        if recentered || self.max <= 0. {
            self.pull = 0.;
        }
        recentered
    }

    pub(super) fn physical(&self, rtl: bool) -> f32 {
        if rtl {
            self.max - self.offset
        } else {
            self.offset
        }
    }

    pub(super) fn record(&mut self, ui: &Ui, id: Id, physical: f32, rtl: bool) {
        let dragged = ui.ctx().is_being_dragged(id.with("area"));
        // PointerMoved and PointerButton can arrive together. The distance
        // from a previous hover position is not part of this drag.
        let physical = if dragged {
            let dx = ui.input(|i| {
                let p = &i.pointer;
                if p.any_pressed() {
                    p.interact_pos()
                        .zip(p.press_origin())
                        .map_or(0., |(at, start)| at.x - start.x)
                } else {
                    p.delta().x
                }
            });
            // Consume a change of direction against the outstanding edge
            // stretch before moving the list in the opposite direction.
            let raw = self.physical(rtl) - self.pull - dx;
            let position = raw.clamp(0., self.max);
            let limit = ui.ctx().screen_rect().width();
            self.pull = (position - raw).clamp(-limit, limit);
            if self.pull != 0. {
                ui.ctx().request_repaint();
            }
            position
        } else {
            self.pull = 0.;
            physical
        };
        let distance = physical - self.physical(rtl);
        if distance.abs() > 0.01 || dragged {
            self.animation = None;
        }
        self.offset = (if rtl { self.max - physical } else { physical }).clamp(0., self.max);
    }

    pub(super) fn rebound(&self, ui: &Ui, id: Id, reset: bool) -> f32 {
        let key = id.with("edge");
        if reset || self.max <= 0. {
            crate::motion::snap(ui, key, 0.);
        }
        if self.pull == 0. {
            return crate::motion::spring(ui, key, 0.);
        }
        // SpringMath.obtainDampingDistance uses the full window extent.
        let limit = ui.ctx().screen_rect().width().max(1.);
        let x = (self.pull.abs() / limit).min(1.);
        let offset = self.pull.signum() * limit * (x - x * x + x * x * x / 3.);
        crate::motion::snap(ui, key, offset);
        offset
    }
}
