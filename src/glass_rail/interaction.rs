// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//! Pointer ownership and indicator springs from NavigationRailInteraction.kt.

use super::*;
use egui::TouchPhase;

pub(super) type Contact = (egui::TouchDeviceId, egui::TouchId);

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

    fn accepts(&self, ui: &Ui, global: Pos2, contact: Option<Contact>) -> bool {
        if self.0.iter().any(|(_, hit)| {
            hit.is_pointer_button_down_on() || hit.clicked_by(egui::PointerButton::Primary)
        }) {
            return true;
        }
        // Native touches without mouse echoes and complete drags between
        // frames have no captured widget. Still respect covering layers.
        ui.input(|i| {
            i.pointer.primary_released() || (contact.is_some() && !i.pointer.primary_down())
        }) && ui.ctx().interaction_snapshot(|s| s.clicked.is_none())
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
    ) -> Option<(usize, usize)> {
        // Slot widths can change without any pointer events. Keep a held
        // tap and its preview attached to the pressed destination.
        if let Some(drag) = &mut self.drag {
            drag.sync_press(slots);
        }
        let to_local = ui
            .ctx()
            .layer_transform_from_global(ui.layer_id())
            .unwrap_or_default();
        let mut committed = None;
        for (order, (global, phase, contact)) in ui.input(crate::glass::navigation_events) {
            // A pointer-only down may receive a native cancel without an
            // echoed touch start. Distinguish that from another finger whose
            // own down we did observe during this press, even across frames.
            if self.drag.is_some_and(|drag| drag.contact.is_none())
                && let Some(other) = contact
            {
                if phase == TouchPhase::Start && !self.other_touches.contains(&other) {
                    self.other_touches.push(other);
                }
                if matches!(phase, TouchPhase::Cancel | TouchPhase::End)
                    && let Some(index) = self.other_touches.iter().position(|c| *c == other)
                {
                    self.other_touches.swap_remove(index);
                    continue;
                }
            }
            match phase {
                TouchPhase::Start => {
                    let Some(targets) = targets else { continue };
                    if self.drag.is_some() || !targets.accepts(ui, global, contact) {
                        continue;
                    }
                    let pos = to_local * global;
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
                    self.other_touches.clear();
                    self.drag = Some(Gesture {
                        contact,
                        density: ui.pixels_per_point(),
                        content_start: slots[0],
                        previous_global: global,
                        movement: Vec2::ZERO,
                        horizontal: !self.expanded,
                        dragging: false,
                        rtl,
                        index,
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
                        && !drag.update(global, to_local.scaling, false, slots, rows)
                    {
                        self.drag = None;
                    }
                }
                TouchPhase::End => {
                    if let Some(mut drag) = self.drag.take() {
                        drag.update(global, to_local.scaling, true, slots, rows);
                        committed = Some((order, drag.index));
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
    previous_global: Pos2,
    movement: Vec2,
    pub(super) horizontal: bool,
    dragging: bool,
    rtl: bool,
    pub(super) index: usize,
    grab: f32,
    position: f32,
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

    fn sync_press(&mut self, slots: &[f32]) {
        if !self.horizontal || self.dragging {
            return;
        }
        let edges = [slots[self.index], slots[self.index + 1]];
        if edges != self.edges {
            // Before crossing slop, edges describe the original slot.
            // Rebase the grab point, preserving any real movement so far.
            let motion = self.position - (self.edges[0] + self.grab);
            let fraction = self.grab / (self.edges[1] - self.edges[0]).max(1.);
            self.grab = fraction * (edges[1] - edges[0]);
            self.position = edges[0] + self.grab + motion;
            self.edges = edges;
        }
    }

    fn update(
        &mut self,
        global: Pos2,
        to_local: f32,
        release: bool,
        slots: &[f32],
        rows: &[Rect],
    ) -> bool {
        // Both samples belong to the current layer in Compose. A moving
        // parent must not consume touch slop or drag a stationary finger.
        let delta = (global - self.previous_global) * to_local;
        self.previous_global = global;
        self.movement += delta;
        if !release && !self.dragging {
            let motion = self.movement.abs();
            if motion.y > TOUCH_SLOP && motion.y > motion.x {
                return false;
            }
            if motion.x > TOUCH_SLOP {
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
        let dx = delta.x * scale * if self.rtl { -1. } else { 1. };
        self.position += dx;
        if release {
            // An unmoved tap belongs to the down hit. Only an actual
            // horizontal displacement can retarget it, including on up.
            if self.dragging || self.movement.x != 0. {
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
        self.advance(dt)
    }

    pub(super) fn advance(&mut self, dt: f32) -> bool {
        let (damping, period) = self.spec;
        self.spring
            .step(self.target, std::f32::consts::TAU / period, damping, dt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn second_slot_press(rtl: bool, x: f32) -> Gesture {
        Gesture {
            contact: None,
            density: 2.,
            content_start: 0.,
            previous_global: pos2(if rtl { 300. - x } else { x }, 0.),
            movement: Vec2::ZERO,
            horizontal: true,
            dragging: false,
            rtl,
            index: 1,
            grab: x - 100.,
            position: x,
            edges: [100., 200.],
            following: false,
            moving_right: false,
        }
    }

    #[test]
    fn preceding_badge_preserves_the_hold_but_real_motion_can_cancel_or_retarget() {
        let slots = [0., 132., 232., 332.];
        let mut rows = [Rect::from_min_size(Pos2::ZERO, vec2(100., 38.)); 3];
        rows[0].max.x = 132.;
        for rtl in [false, true] {
            let mut g = second_slot_press(rtl, 104.);
            let down = g.previous_global;
            let sign = if rtl { -1. } else { 1. };
            g.sync_press(&slots);
            assert_eq!(g.edges, [132., 232.]);
            assert_eq!(g.position, 136.);

            let mut jitter = g;
            assert!(jitter.update(down + vec2(sign, 0.), 1., true, &slots, &rows));
            assert_eq!(jitter.index, 1);
            let mut swipe = g;
            assert!(!swipe.update(down + vec2(0., 20.), 1., false, &slots, &rows));

            let left = down - vec2(20. * sign, 0.);
            assert!(g.update(left, 1., false, &slots, &rows));
            assert_eq!(g.index, 0);
            assert!(g.update(down, 1., true, &slots, &rows));
            assert_eq!(g.index, 1);
        }
    }

    #[test]
    fn drag_trail_resets_on_vertical_motion_and_reversal_leads_with_the_pointer() {
        for rtl in [false, true] {
            let slots = [0., 100., 200., 300.];
            let rows = [Rect::from_min_size(Pos2::ZERO, vec2(100., 38.)); 3];
            let point = |x, y| pos2(if rtl { 300. - x } else { x }, y);
            let mut g = second_slot_press(rtl, 150.);
            assert!(g.update(point(150., 0.), 0.5, false, &slots, &rows));
            assert!(!g.dragging);
            assert!(g.update(point(170., 0.), 1., false, &slots, &rows));
            assert_eq!(g.edges, [90., 220.]); // 60 physical pixels at 2x.
            assert!(g.update(point(170., 12.), 1., false, &slots, &rows));
            assert_eq!(g.edges, [120., 220.]);
            assert!(g.update(point(220., 12.), 1., false, &slots, &rows));
            assert_eq!(g.edges, [170., 270.]);
            assert!(g.update(point(190., 12.), 1., false, &slots, &rows));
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
