// SPDX-License-Identifier: GPL-3.0-only

//! The host changes the child ID each time a navigation transition reverses.
//! egui's temporary data otherwise keeps every obsolete gesture and tween
//! until shutdown. Keep one row of state per live bar and viewport instead.

use super::{Motion, motion::Content};
use egui::{Context, Id, Response, ViewportId};
use std::{collections::HashMap, sync::Arc};

#[derive(Default)]
struct Bars {
    rows: HashMap<(ViewportId, Id), Session>,
    installed: bool,
    watch_children: bool,
}

// Cloning Memory into another window must never copy its held pointer,
// keyboard state or cleanup registration.
impl Clone for Bars {
    fn clone(&self) -> Self {
        Self::default()
    }
}

pub(super) struct Session {
    pub(super) motion: Motion,
    pub(super) content: Vec<Content>,
    pub(super) keys: Vec<(Id, usize)>,
    pub(super) hits: Vec<Response>,
    pub(super) extra_touches: Vec<super::Contact>,
}

fn bars<R>(ctx: &Context, visit: impl FnOnce(&mut Bars) -> R) -> R {
    ctx.data_mut(|data| visit(data.get_temp_mut_or_default(Id::NULL)))
}

fn finish(ctx: &Context) {
    if !ctx.will_discard() {
        let viewport = ctx.viewport_id();
        let frame = ctx.cumulative_frame_nr_for(viewport);
        bars(ctx, |bars| {
            bars.rows
                .retain(|(owner, _), bar| viewport != *owner || bar.motion.frame == frame);
        });
    }
}

fn check_viewports(ctx: &Context) {
    // New immediate viewports can be absent from their parent's input
    // until the next frame. Check for closures before creating children.
    if ctx.viewport_id() == ViewportId::ROOT && ctx.current_pass_index() == 0 {
        let mut rows = bars(ctx, |bars| std::mem::take(&mut bars.rows));
        ctx.input(|i| {
            rows.retain(|(owner, _), _| {
                *owner == ViewportId::ROOT || i.raw.viewports.contains_key(owner)
            })
        });
        bars(ctx, |bars| bars.rows = rows);
    }
}

impl Session {
    pub(super) fn take(
        ctx: &Context,
        key: (ViewportId, Id),
        count: usize,
        target: [f32; 2],
    ) -> Self {
        let (existing, install, watch) = bars(ctx, |bars| {
            let install = !std::mem::replace(&mut bars.installed, true);
            let watch =
                key.0 != ViewportId::ROOT && !std::mem::replace(&mut bars.watch_children, true);
            (bars.rows.remove(&key), install, watch)
        });
        if install {
            ctx.on_end_pass("miuix::glass_navigation", Arc::new(finish));
        }
        if watch {
            ctx.on_begin_pass(
                "miuix::glass_navigation_viewports",
                Arc::new(check_viewports),
            );
        }
        existing.unwrap_or_else(|| Self {
            motion: Motion::new(target),
            content: vec![Content::default(); count],
            keys: Vec::new(),
            hits: Vec::with_capacity(count),
            extra_touches: Vec::new(),
        })
    }

    // Keep each surviving item ID stable as well as its tint. Tab traversal
    // uses the previous frame's focused ID, even after request_focus.
    pub(super) fn align_items(
        &mut self,
        ctx: &Context,
        row: Id,
        count: usize,
        key: impl Fn(usize) -> Id,
    ) {
        if self.keys.is_empty() {
            self.keys.extend((0..count).map(|i| (key(i), i)));
            return;
        }
        let same_count = self.keys.len() == count;
        if same_count && (0..count).all(|i| self.keys[i].0 == key(i)) {
            return;
        }
        let mut moved = vec![None; self.keys.len()];
        let mut next = vec![Content::default(); count];
        let mut keys: Vec<_> = (0..count).map(|i| (key(i), i)).collect();
        for (i, (key, token)) in keys.iter_mut().enumerate() {
            // Match indistinguishable destinations in occurrence order.
            if let Some(old) =
                (0..self.keys.len()).find(|&j| moved[j].is_none() && self.keys[j].0 == *key)
            {
                moved[old] = Some(i);
                next[i] = std::mem::take(&mut self.content[old]);
                if same_count {
                    *token = self.keys[old].1;
                }
            } else if same_count {
                *token = count; // Assigned a vacated ID below.
            }
        }
        if same_count {
            // Recycle removed IDs so a capsule-level pointer drag survives
            // even a translation. Never pass keyboard focus to a replacement.
            let free = self
                .keys
                .iter()
                .zip(&moved)
                .filter_map(|(item, new)| new.is_none().then_some(item.1));
            let replacements = keys.iter_mut().filter(|item| item.1 == count);
            ctx.memory_mut(|memory| {
                for (item, token) in replacements.zip(free) {
                    item.1 = token;
                    memory.surrender_focus(row.with(token));
                }
            });
        }
        self.content = next;
        self.keys = keys;
        // A count change also replaces the row ID and cancels its input.
        if moved.len() != count {
            return;
        }
        let map = |index: usize| moved[index];
        let state = &mut self.motion;
        state.armed = state.armed.map(|index| index.and_then(map));
        state.focus_target = state.focus_target.and_then(map);
        state.feedback = state
            .feedback
            .and_then(|(i, changed)| map(i).map(|j| (j, changed)));
    }

    pub(super) fn save(mut self, ctx: &Context, key: (ViewportId, Id)) {
        // Never keep a Context through a Response in its own cache.
        self.hits.clear();
        bars(ctx, |bars| {
            bars.rows.insert(key, self);
        });
    }

    #[cfg(test)]
    pub(super) fn motion(ctx: &Context, id: Id) -> Option<Motion> {
        let viewport = ctx.viewport_id();
        bars(ctx, |bars| {
            bars.rows.get(&(viewport, id)).map(|bar| bar.motion)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::GlassNavigationBar;

    #[test]
    fn indistinguishable_items_keep_their_occurrence_order() {
        let ctx = Context::default();
        let id = Id::new("items");
        let mut row = Session::take(&ctx, (ViewportId::ROOT, id), 3, [3., 93.]);
        row.align_items(&ctx, id, 3, |i| Id::new(["A", "A", "B"][i]));
        row.motion.armed = [Some(0), Some(1)];
        row.align_items(&ctx, id, 3, |i| Id::new(["B", "A", "A"][i]));
        assert_eq!(row.motion.armed, [Some(1), Some(2)]);
    }

    #[test]
    fn new_transition_ids_release_the_old_rows_and_reuse_live_buffers() {
        let ctx = Context::default();
        let draw = |generation| {
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.push_id(generation, |ui| {
                        let mut selected = 0;
                        ui.add(
                            GlassNavigationBar::new(&mut selected, &["A", "B"])
                                .default_window_insets_padding(false),
                        );
                    });
                });
            });
            bars(&ctx, |live| {
                assert_eq!(live.rows.len(), 1);
                let row = live.rows.values().next().unwrap();
                assert!(row.hits.is_empty());
                (row.hits.as_ptr(), row.content.as_ptr())
            })
        };
        for generation in 0..16 {
            assert_eq!(draw(generation), draw(generation));
        }
        let _ = ctx.run(Default::default(), |_| {});
        assert!(bars(&ctx, |bars| bars.rows.is_empty()));
    }

    #[test]
    fn identically_named_bars_in_two_windows_do_not_share_or_dispose_a_press() {
        let ctx = Context::default();
        let child = ViewportId::from_hash_of("other");
        let id = Id::new("navigation");
        let draw = |viewport_id, owner| {
            let mut input = egui::RawInput {
                viewport_id,
                ..Default::default()
            };
            input.viewports.entry(child).or_default().parent = Some(ViewportId::ROOT);
            let _ = ctx.run(input, |ctx| {
                let key = (viewport_id, id);
                let mut row = Session::take(ctx, key, 2, [3., 93.]);
                assert!(row.motion.armed[0].is_none_or(|index| index == owner));
                row.motion.armed[0] = Some(owner);
                row.motion.frame = ctx.cumulative_frame_nr();
                row.save(ctx, key);
            });
        };
        draw(ViewportId::ROOT, 0);
        draw(child, 1);
        draw(ViewportId::ROOT, 0);
        assert_eq!(bars(&ctx, |bars| bars.rows.len()), 2);
        let restored = Context::default();
        let memory = ctx.memory(Clone::clone);
        restored.memory_mut(|m| *m = memory);
        assert!(bars(&restored, |bars| bars.rows.is_empty()));
        let _ = ctx.run(Default::default(), |ctx| {
            assert_eq!(bars(ctx, |bars| bars.rows.len()), 1);
            assert_eq!(Session::motion(ctx, id).unwrap().armed[0], Some(0));
        });
        assert!(bars(&ctx, |bars| bars.rows.is_empty()));
    }
}
