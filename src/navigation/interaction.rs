// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//! Press ownership for selectable destinations and the rail toggle.

use egui::{Event, Id, Key, PointerButton, Pos2, Response, TouchPhase, Ui, response::Flags};

#[derive(Clone, Copy)]
struct Press {
    frame: u64,
    target: Id,
    origin: Pos2,
    last: Pos2,
    contact: Option<(egui::TouchDeviceId, egui::TouchId)>,
    pointer_backed: bool,
    drag_at_down: Option<Id>,
}

#[derive(Default)]
pub(super) struct Input {
    held: Option<Id>,
    tap: Option<Id>,
    cancelled: bool,
    focused: Option<Id>,
    frame: u64,
}

impl Input {
    // Read the group once. A second finger over another destination must
    // neither move nor finish the original press.
    pub(super) fn read<'a>(
        ui: &Ui,
        group: Id,
        hits: impl Iterator<Item = &'a Response> + Clone,
    ) -> Self {
        Self::read_taps(ui, group, hits, None)
    }

    pub(super) fn read_taps<'a>(
        ui: &Ui,
        group: Id,
        hits: impl Iterator<Item = &'a Response> + Clone,
        mut taps: Option<&mut Vec<(usize, usize)>>,
    ) -> Self {
        let id = group.with("navigation-pointer");
        let frame = ui.ctx().cumulative_frame_nr();
        let mut press = ui.data(|d| d.get_temp::<Press>(id));
        let (allowed, focused) = ui.memory(|m| (m.allows_interaction(ui.layer_id()), m.focused()));
        let mut result = Self {
            focused,
            frame,
            ..Self::default()
        };
        if !ui.is_enabled() || !ui.input(|i| i.focused) || !allowed {
            ui.data_mut(|d| d.remove::<Press>(id));
            result.cancelled = true;
            return result;
        }
        let events = ui.input(|input| {
            // An unowned move, wheel or release cannot begin a gesture.
            // Avoid building a paired event list on every scroll frame.
            if press.is_none()
                && !input.events.iter().any(|event| {
                    matches!(
                        event,
                        Event::PointerButton {
                            pressed: true,
                            button: PointerButton::Primary,
                            ..
                        } | Event::Touch {
                            phase: TouchPhase::Start,
                            ..
                        }
                    )
                })
            {
                return Vec::new();
            }
            let mut events = crate::glass::navigation_events(input);
            // PointerGone also follows successful touch releases. Preserve
            // the ordering so it only cancels a press still in flight.
            let count = events.len();
            for (order, event) in input.events.iter().enumerate() {
                if matches!(event, Event::PointerGone) {
                    events.push((order, (Pos2::ZERO, TouchPhase::Cancel, None)));
                }
            }
            if events.len() > count {
                events.sort_unstable_by_key(|(order, _)| *order);
            }
            events
        });
        if press.is_none() && events.is_empty() {
            return result;
        }
        let layer = ui.layer_id();
        let to_local = ui
            .ctx()
            .layer_transform_from_global(layer)
            .unwrap_or_default();
        let slop = ui.ctx().options(|o| o.input_options.max_click_dist);
        let visible = |pos| {
            ui.ctx().layer_id_at(pos).is_some_and(|top| {
                top == layer || ui.memory(|m| m.areas().parent_layer(layer) == Some(top))
            })
        };
        let target = |pos: Pos2| {
            let local = to_local * pos;
            hits.clone().enumerate().find(|(_, hit)| {
                let r = hit.interact_rect;
                hit.enabled() && r.contains(local) && local.x < r.right() && local.y < r.bottom()
            })
        };
        // Keep screen coordinates for movement thresholds. A scroll or a
        // translated parent can move the target while the finger is still.
        press = press.filter(|p| {
            // A drag-only parent can already hold the pointer on down.
            // A later handoff consumes this click, even when the next
            // event is up and only drag_stopped still names the owner.
            let taken = p.pointer_backed
                && ui.ctx().interaction_snapshot(|s| {
                    s.dragged
                        .or(s.drag_stopped)
                        .is_some_and(|owner| owner != p.target && Some(owner) != p.drag_at_down)
                });
            frame.wrapping_sub(p.frame) <= 1
                && !taken
                && target(p.last).is_some_and(|(_, hit)| hit.id == p.target)
                && visible(p.last)
        });
        // egui hit-tests at the last pointer position of a batch. Earlier
        // complete taps may belong to another cell in this same captured row.
        let queued = taps.is_some()
            && events
                .iter()
                .filter(|(_, (_, phase, _))| *phase == TouchPhase::Start)
                .nth(1)
                .is_some()
            && ui.input(|i| i.pointer.button_clicked(PointerButton::Primary))
            && ui.ctx().interaction_snapshot(|snapshot| {
                // The final tap can land on a gap or disabled destination.
                // Its shield belongs to this row. Still require each original
                // down and up to hit the same enabled destination below.
                snapshot.clicked.is_some_and(|owner| {
                    owner == group.with("surface")
                        || hits
                            .clone()
                            .any(|hit| owner == hit.id || owner == hit.id.with("surface"))
                })
            });
        for (order, (pos, phase, contact)) in events {
            match phase {
                TouchPhase::Start => {
                    let Some((_, hit)) = target(pos) else {
                        continue;
                    };
                    if press.is_some() {
                        continue;
                    }
                    // navigation_events retains the native start in both
                    // echo orders. Only an unpaired touch lacks a pointer
                    // hit test and must rely on the layer and clipped cell.
                    let primary_down = |event: &Event| {
                        matches!(
                            event,
                            Event::PointerButton {
                                pos: down,
                                button: PointerButton::Primary,
                                pressed: true,
                                ..
                            } if *down == pos
                        )
                    };
                    let pointer_backed =
                        contact.is_none() || ui.input(|i| i.events.iter().any(primary_down));
                    if ((!pointer_backed || queued) && visible(pos))
                        || hit.is_pointer_button_down_on()
                        || hit.clicked_by(PointerButton::Primary)
                    {
                        press = Some(Press {
                            frame,
                            target: hit.id,
                            origin: pos,
                            last: pos,
                            contact,
                            pointer_backed,
                            drag_at_down: ui.ctx().dragged_id(),
                        });
                    }
                }
                TouchPhase::Cancel => {
                    // A pointer-first backend may send PointerGone just
                    // before the initiating finger's Touch::End.
                    if press.is_some_and(|p| p.contact.is_some())
                        && ui.input(|i| matches!(i.events[order], Event::PointerGone))
                    {
                        continue;
                    }
                    if press.is_some_and(|p| {
                        contact.is_none() || p.contact.is_none() || p.contact == contact
                    }) {
                        press = None;
                    }
                }
                TouchPhase::Move | TouchPhase::End => {
                    let Some(p) = &mut press else { continue };
                    if contact != p.contact {
                        continue;
                    }
                    let Some((index, hit)) = target(pos) else {
                        press = None;
                        continue;
                    };
                    if p.origin.distance(pos) > slop || hit.id != p.target || !visible(pos) {
                        press = None;
                    } else if phase == TouchPhase::End {
                        result.tap = Some(p.target);
                        if let Some(taps) = &mut taps {
                            taps.push((order, index));
                        }
                        press = None;
                    } else {
                        p.last = pos;
                    }
                }
            }
        }
        ui.data_mut(|data| {
            if let Some(mut press) = press {
                press.frame = frame;
                result.held = Some(press.target);
                data.insert_temp(id, press);
            } else {
                data.remove::<Press>(id);
            }
        });
        result
    }

    pub(super) fn update(&self, ui: &Ui, hit: &mut Response) -> bool {
        self.update_with(ui, hit, |_| {})
    }

    pub(super) fn update_with(
        &self,
        ui: &Ui,
        hit: &mut Response,
        mut activate: impl FnMut(usize),
    ) -> bool {
        let id = hit.id.with("navigation-keys");
        if self.cancelled || !hit.enabled() {
            hit.flags
                .remove(Flags::FAKE_PRIMARY_CLICKED | Flags::CLICKED);
            ui.data_mut(|d| d.remove::<(u64, [bool; 2])>(id));
            return false;
        }
        // A selectable tab owns its finger until release or cancellation.
        // Do not report egui's synthetic context click during that hold.
        if self.held == Some(hit.id) {
            hit.flags.remove(Flags::LONG_TOUCHED);
        }
        let frame = self.frame;
        let previous = ui.data(|d| d.get_temp::<(u64, [bool; 2])>(id));
        let mut held = [false; 2];
        let mut activated = false;
        #[cfg(feature = "accesskit")]
        if super::accessibility::clicks(ui, hit, &mut activate) {
            activated = true;
        }
        if self.focused == Some(hit.id) {
            if let Some((last, keys)) = previous
                && frame.wrapping_sub(last) <= 1
            {
                held = keys;
            }
            // Commit on matching key release and preserve keyboard-independent actions.
            ui.input(|input| {
                for (order, event) in input.events.iter().enumerate() {
                    if matches!(event, Event::WindowFocused(false)) {
                        held = [false; 2];
                    }
                    if let Event::Key {
                        key,
                        pressed,
                        repeat,
                        ..
                    } = *event
                    {
                        match key {
                            Key::Enter | Key::Space => {
                                let slot = &mut held[usize::from(key == Key::Space)];
                                if pressed {
                                    hit.flags.remove(Flags::FAKE_PRIMARY_CLICKED);
                                    *slot |= !repeat;
                                } else if std::mem::take(slot) {
                                    activated = true;
                                    activate(order);
                                }
                            }
                            Key::Escape if pressed => held = [false; 2],
                            _ => {}
                        }
                    }
                }
            });
        }
        if hit.flags.contains(Flags::FAKE_PRIMARY_CLICKED) {
            activate(usize::MAX);
        }
        if held.contains(&true) {
            ui.data_mut(|d| d.insert_temp(id, (frame, held)));
        } else if previous.is_some() {
            ui.data_mut(|d| d.remove::<(u64, [bool; 2])>(id));
        }
        let tapped = self.tap == Some(hit.id);
        if !tapped && hit.clicked_by(PointerButton::Primary) {
            hit.flags.remove(Flags::CLICKED);
        }
        if activated || (tapped && !hit.clicked()) {
            hit.flags.insert(Flags::FAKE_PRIMARY_CLICKED);
        }
        held.contains(&true) || self.held == Some(hit.id)
    }
}
