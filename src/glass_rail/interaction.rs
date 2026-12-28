// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//! Pointer ownership and indicator springs from NavigationRailInteraction.kt.

use super::*;
use egui::TouchPhase;

type Contact = (egui::TouchDeviceId, egui::TouchId);

pub(super) struct PressTargets(Vec<(usize, Response)>);

impl PressTargets {
    pub(super) fn read(ui: &Ui, id: egui::Id, primary: usize) -> Self {
        Self(
            (0..primary)
                .filter_map(|i| {
                    let hit = ui.ctx().read_response(id.with(i))?;
                    (hit.enabled() && hit.layer_id == ui.layer_id()).then_some((i, hit))
                })
                .collect(),
        )
    }

    fn accepts(&self, ui: &Ui, global: Pos2) -> bool {
        if self.0.iter().any(|(_, hit)| {
            hit.is_pointer_button_down_on() || hit.clicked_by(egui::PointerButton::Primary)
        }) {
            return true;
        }
        // A complete drag between two frames gives egui neither a click
        // nor a captured widget. Don't replay it through a covering layer.
        ui.input(|i| i.pointer.primary_released())
            && ui.ctx().interaction_snapshot(|s| s.clicked.is_none())
            && ui.ctx().layer_id_at(global).is_some_and(|layer| {
                layer == ui.layer_id()
                    || ui.memory(|m| m.areas().parent_layer(ui.layer_id()) == Some(layer))
            })
    }

    fn slot(&self, pos: Pos2, rtl: bool) -> Option<(usize, Rect)> {
        // Interpolating rows can intersect. Match the closest normalized
        // centre of an actual slot, excluding padding and the pinned header.
        let mut nearest = None;
        let mut distance = f32::INFINITY;
        for (index, hit) in &self.0 {
            let clip = hit.interact_rect;
            let inside_x = if rtl {
                clip.left() < pos.x && pos.x <= clip.right()
            } else {
                clip.left() <= pos.x && pos.x < clip.right()
            };
            if !inside_x || pos.y < clip.top() || pos.y >= clip.bottom() {
                continue;
            }
            let row = hit.rect;
            let d = (pos - row.center()) / row.size().max(Vec2::splat(1.));
            let candidate = d.length_sq();
            if candidate < distance {
                nearest = Some((*index, row));
                distance = candidate;
            }
        }
        nearest
    }
}

impl State {
    pub(super) fn gestures(
        &mut self,
        ui: &Ui,
        targets: Option<&PressTargets>,
        slots: &[f32],
        rows: &[Rect],
        rtl: bool,
    ) -> Option<usize> {
        let to_local = ui
            .ctx()
            .layer_transform_from_global(ui.layer_id())
            .unwrap_or_default();
        let mut committed = None;
        for (_, (global, phase, contact)) in ui.input(crate::glass::navigation_events) {
            let pos = to_local * global;
            match phase {
                TouchPhase::Start => {
                    let Some(targets) = targets else { continue };
                    if self.drag.is_some() || !targets.accepts(ui, global) {
                        continue;
                    }
                    let Some((index, row)) = targets.slot(pos, rtl) else {
                        continue;
                    };
                    let x = if rtl {
                        row.right() - pos.x
                    } else {
                        pos.x - row.left()
                    };
                    let grab =
                        (x / row.width().max(1.)).clamp(0., 1.) * (slots[index + 1] - slots[index]);
                    self.drag = Some(Gesture {
                        contact,
                        density: ui.pixels_per_point(),
                        content_start: slots[0],
                        origin: pos,
                        horizontal: !self.expanded,
                        dragging: false,
                        rtl,
                        index,
                        last_x: pos.x,
                        grab,
                        position: slots[index] + grab,
                        edges: [slots[index], slots[index + 1]],
                        following: false,
                        moving_right: false,
                    });
                }
                TouchPhase::Cancel => {
                    if self.drag.is_some_and(|g| {
                        contact.is_none() || g.contact.is_none() || g.contact == contact
                    }) {
                        self.drag = None;
                    }
                }
                _ if self.drag.is_none_or(|g| g.contact != contact) => continue,
                TouchPhase::Move => {
                    if let Some(drag) = &mut self.drag
                        && !drag.update(pos, false, slots, rows)
                    {
                        self.drag = None;
                    }
                }
                TouchPhase::End => {
                    if let Some(mut drag) = self.drag.take() {
                        drag.update(pos, true, slots, rows);
                        committed = Some(drag.index);
                    }
                }
            }
        }
        committed
    }
}

#[derive(Clone, Copy)]
pub(super) struct Gesture {
    contact: Option<Contact>,
    density: f32,
    content_start: f32,
    origin: Pos2,
    pub(super) horizontal: bool,
    dragging: bool,
    rtl: bool,
    pub(super) index: usize,
    grab: f32,
    position: f32,
    last_x: f32,
    pub(super) edges: [f32; 2],
    following: bool,
    moving_right: bool,
}

impl Gesture {
    pub(super) fn invalidated(self, rtl: bool, density: f32, start: f32) -> bool {
        // These changes restart pointerInput upstream. Width-only changes
        // (for instance an appearing badge) keep the same recognizer.
        self.rtl != rtl || self.density != density || self.content_start != start
    }

    fn update(&mut self, pos: Pos2, release: bool, slots: &[f32], rows: &[Rect]) -> bool {
        let delta = pos - self.origin;
        if !release && !self.dragging {
            if delta.y.abs() > TOUCH_SLOP && delta.y.abs() > delta.x.abs() {
                return false;
            }
            if delta.x.abs() > TOUCH_SLOP {
                if !self.horizontal {
                    return false;
                }
                self.dragging = true;
            }
        }
        if !self.horizontal {
            return true;
        }
        // Integrate pointer deltas in logical slot coordinates, even if
        // badge changes or morphing move the slot under a stationary finger.
        let scale = (slots[self.index + 1] - slots[self.index]) / rows[self.index].width().max(1.);
        let dx = (pos.x - self.last_x) * scale * if self.rtl { -1. } else { 1. };
        self.last_x = pos.x;
        self.position += dx;
        if release {
            if self.dragging || delta.x != 0. {
                self.index = slot_at(slots, self.position);
            }
        } else if self.dragging {
            let index = slot_at(slots, self.position);
            let w = drag_width(slots, self.position);
            let min = slots[0] - 3.;
            let max = slots[slots.len() - 1] + 3.;
            let left = (self.position - self.grab).clamp(min, (max - w).max(min));
            let right = left + w;
            self.following = index == self.index;
            self.moving_right = dx > 0.;
            let trail = if self.following {
                (dx.abs() * 4.).min(60. / self.density)
            } else {
                0.
            };
            self.edges = [
                if dx > 0. && right < max {
                    left - trail
                } else {
                    left
                },
                if dx < 0. && left > min {
                    right + trail
                } else {
                    right
                },
            ];
            self.index = index;
        }
        true
    }
}

#[derive(Clone, Copy)]
pub(super) struct Edge {
    spring: Spring,
    target: f32,
    spec: (f32, f32),
}

impl Edge {
    pub(super) fn at(value: f32) -> Self {
        Self {
            spring: Spring::at(value),
            target: value,
            spec: (0.7, 0.4),
        }
    }

    pub(super) fn value(&self) -> f32 {
        self.spring.value
    }

    pub(super) fn step(
        &mut self,
        target: f32,
        right: bool,
        drag: Option<Gesture>,
        dt: f32,
    ) -> bool {
        // animateTo keeps its spring until its target actually changes.
        // Crossing a slot uses the pointer direction even if a spring lags
        // behind a fast reversal. Settling compares each edge independently.
        if target != self.target {
            self.target = target;
            let motion = drag.filter(|g| g.dragging);
            let forward = motion.map_or(target > self.value(), |g| g.moving_right);
            self.spec = if motion.is_some_and(|g| g.following) {
                (1., 0.15)
            } else if forward == right {
                (0.7, 0.4)
            } else {
                (0.75, 0.5)
            };
        }
        let (damping, period) = self.spec;
        self.spring
            .step(target, std::f32::consts::TAU / period, damping, dt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_trail_resets_on_vertical_motion_and_reversal_leads_with_the_pointer() {
        for rtl in [false, true] {
            let slots = [0., 100., 200., 300.];
            let rows = [Rect::from_min_size(Pos2::ZERO, vec2(100., 38.)); 3];
            let point = |x, y| pos2(if rtl { 300. - x } else { x }, y);
            let mut g = Gesture {
                contact: None,
                density: 2.,
                content_start: 0.,
                origin: point(150., 0.),
                horizontal: true,
                dragging: false,
                rtl,
                index: 1,
                grab: 50.,
                position: 150.,
                last_x: 150.,
                edges: [100., 200.],
                following: false,
                moving_right: false,
            };
            assert!(g.update(point(170., 0.), false, &slots, &rows));
            assert_eq!(g.edges, [90., 220.]); // 60 physical pixels at 2x.
            assert!(g.update(point(170., 12.), false, &slots, &rows));
            assert_eq!(g.edges, [120., 220.]);
            assert!(g.update(point(220., 12.), false, &slots, &rows));
            assert_eq!(g.edges, [170., 270.]);
            assert!(g.update(point(190., 12.), false, &slots, &rows));
            // Both springs still lag to the left of their targets. After
            // reversing across a slot the logical left edge must lead.
            let mut left = Edge::at(100.);
            let mut right = Edge::at(200.);
            left.step(g.edges[0], false, Some(g), 0.016);
            right.step(g.edges[1], true, Some(g), 0.016);
            assert!(left.value() - 100. > right.value() - 200.);
        }
    }
}
