// SPDX-License-Identifier: GPL-3.0-only

//! A synchronous close still drew a modal. egui suppresses focus below
//! that layer during the next layout, and the owner may already have
//! unmounted the sheet after receiving `finished`.

use egui::{Context, Id, LayerId, ViewportId, mutex::Mutex};
use std::sync::Arc;

struct FocusReturn {
    owner: ViewportId,
    pass: u64,
    layer: LayerId,
    target: Id,
}

type Queue = Mutex<Vec<FocusReturn>>;

#[derive(Default)]
struct Hook(Option<Arc<Queue>>);

// A cloned Memory does not inherit the original Context's callback.
impl Clone for Hook {
    fn clone(&self) -> Self {
        Self::default()
    }
}

pub(super) fn defer(ctx: &Context, layer: LayerId, target: Id) {
    let (queue, install) = ctx.data_mut(|d| {
        let slot = &mut d.get_temp_mut_or_default::<Hook>(Id::NULL).0;
        let install = slot.is_none();
        (slot.get_or_insert_default().clone(), install)
    });
    let owner = ctx.viewport_id();
    let pass = ctx.cumulative_pass_nr();
    {
        let mut pending = queue.lock();
        pending.retain(|r| r.owner != owner || r.layer != layer);
        pending.push(FocusReturn {
            owner,
            pass,
            layer,
            target,
        });
    }
    if install {
        ctx.on_end_pass(
            "miuix::sheet::focus",
            Arc::new(move |ctx| finish(ctx, &queue, None)),
        );
    }
}

pub(super) fn resume(ctx: &Context, layer: LayerId) {
    let queue = ctx.data_mut(|d| d.get_temp_mut_or_default::<Hook>(Id::NULL).0.clone());
    if let Some(queue) = queue {
        finish(ctx, &queue, Some(layer));
    }
}

fn finish(ctx: &Context, queue: &Queue, mounted: Option<LayerId>) {
    if queue.lock().is_empty() {
        return;
    }
    let owner = ctx.viewport_id();
    let pass = ctx.cumulative_pass_nr();
    let modal = ctx.memory(|m| m.top_modal_layer());
    let mut next = None;
    ctx.input(|input| {
        queue.lock().retain(|r| {
            if r.owner != owner {
                return owner != ViewportId::ROOT || input.raw.viewports.contains_key(&r.owner);
            }
            if r.pass == pass || mounted.is_some_and(|layer| layer != r.layer) {
                return true;
            }
            if Some(r.layer) == modal
                && r.pass.wrapping_add(1) == pass
                && !input.pointer.any_pressed()
            {
                next = Some((r.layer, r.target));
            }
            false
        });
    });
    if let Some((layer, target)) = next {
        super::restore_focus(ctx, layer, target);
    }
}
