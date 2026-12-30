// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from PopupPointerInput.kt (Apache-2.0).

use super::{RecordedRows, replay_rows, store_popup_with_input, viewport_key};
use egui::{
    Context, Id, LayerId, Order, Painter, Rect, Ui, UiBuilder, UiStackInfo, emath::TSTransform,
    vec2,
};

/// Draw custom popup rows while a submenu covers them or the popup is closing.
///
/// Call this in place of the live area, including its backdrop. The closure
/// runs on a disabled, isolated layer at the supplied coordinates. Only its
/// painting is replayed, with the destination painter's opacity and clipping.
/// Give each panel a stable, distinct id. Keep application mutations and
/// separate windows outside the closure. The host owns animation and focus
/// restoration when leaving the interactive state.
///
/// ```
/// use miuix::{egui, list_popup::paint_inert_popup};
/// let ctx = egui::Context::default();
/// let _ = ctx.run(Default::default(), |ctx| {
///     let id = egui::Id::new("closing actions");
///     let bounds = egui::Rect::from_min_size(egui::pos2(20., 40.), egui::vec2(180., 36.));
///     let mut painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, id));
///     painter.set_opacity(0.5);
///     paint_inert_popup(&painter, id, bounds, |ui| {
///         let _ = ui.button("Rename");
///     });
/// });
/// ```
pub fn paint_inert_popup(painter: &Painter, id: Id, bounds: Rect, content: impl FnOnce(&mut Ui)) {
    if !bounds.is_finite()
        || !bounds.is_positive()
        || painter.opacity() <= 0.
        || !painter.is_visible()
        || !painter.clip_rect().intersects(bounds)
    {
        return;
    }
    let ctx = painter.ctx();
    let layer = LayerId::new(
        Order::Background,
        viewport_key(ctx, id.with("miuix.popup.inert")),
    );
    let start = ctx.graphics_mut(|g| g.entry(layer).next_idx().0);
    inert_popup_ui(ctx, layer, bounds, UiStackInfo::default(), content);
    let rows = RecordedRows::capture(ctx, layer, start, bounds, None);
    replay_rows(painter, &rows.shapes, bounds, TSTransform::IDENTITY);
}

pub(crate) fn inert_popup_ui<R>(
    ctx: &Context,
    layer: LayerId,
    bounds: Rect,
    info: UiStackInfo,
    content: impl FnOnce(&mut Ui) -> R,
) -> R {
    store_popup_with_input(ctx, layer.id, None::<()>, [None; 2], Some(layer));
    let builder = UiBuilder::new()
        .layer_id(layer)
        .max_rect(bounds)
        .ui_stack_info(info)
        .closable();
    record_inert_ui(ctx, layer, bounds, builder, content)
}

// The owner registers the layer for cleanup. PopupLayout already does so
// with its own state, keeping the same UI id and scroll offsets when covered.
pub(super) fn record_inert_ui<R>(
    ctx: &Context,
    layer: LayerId,
    bounds: Rect,
    builder: UiBuilder,
    content: impl FnOnce(&mut Ui) -> R,
) -> R {
    // Disabled widgets still participate in egui's layer occlusion test.
    // The next pass uses the context's search radius. Move the whole hit
    // map beyond it without moving recorded shapes.
    let screen = ctx.screen_rect();
    let margin = screen
        .width()
        .max(ctx.style().interaction.interact_radius + 1.);
    let shift = screen.right() - bounds.left() + margin;
    ctx.set_transform_layer(layer, TSTransform::from_translation(vec2(shift, 0.)));

    // An application row can query raw input or set the cursor and IME
    // directly. Restore the foreground's state even if the callback unwinds.
    let _restore = isolate_input(ctx);
    let mut ui = Ui::new(ctx.clone(), layer.id, builder.disabled());
    ui.style_mut().interaction.interact_radius = 0.;
    ui.set_opacity(1.);
    content(&mut ui)
}

pub(crate) fn isolate_input(ctx: &Context) -> impl Drop + '_ {
    struct Restore<F: FnOnce()>(Option<F>);
    impl<F: FnOnce()> Drop for Restore<F> {
        fn drop(&mut self) {
            if let Some(restore) = self.0.take() {
                restore();
            }
        }
    }

    // Preserve layout, timing and DPI while hiding derived gesture state
    // (including multi-touch and pinch) as well as the raw event stream.
    let focus = ctx.memory(|m| m.focused());
    let mut input = ctx.input_mut(|i| {
        let mut live = std::mem::take(i);
        i.screen_rect = live.screen_rect;
        i.pixels_per_point = live.pixels_per_point;
        i.max_texture_side = live.max_texture_side;
        i.time = live.time;
        i.predicted_dt = live.predicted_dt;
        i.stable_dt = live.stable_dt;
        i.unstable_dt = live.unstable_dt;
        i.raw.viewport_id = live.raw.viewport_id;
        std::mem::swap(&mut i.raw.viewports, &mut live.raw.viewports);
        i.raw.screen_rect = live.raw.screen_rect;
        i.raw.max_texture_side = live.raw.max_texture_side;
        i.raw.time = live.raw.time;
        i.raw.predicted_dt = live.raw.predicted_dt;
        i.raw.system_theme = live.raw.system_theme;
        i.raw.focused = false;
        live
    });
    let mut output = ctx.output_mut(|o| {
        let mut live = std::mem::take(o);
        o.num_completed_passes = live.num_completed_passes;
        std::mem::swap(
            &mut o.request_discard_reasons,
            &mut live.request_discard_reasons,
        );
        live
    });
    Restore(Some(move || {
        ctx.input_mut(|i| {
            std::mem::swap(&mut input.raw.viewports, &mut i.raw.viewports);
            *i = input;
        });
        ctx.output_mut(|o| {
            output.request_discard_reasons = std::mem::take(&mut o.request_discard_reasons);
            *o = output;
        });
        ctx.memory_mut(|m| {
            if m.focused() != focus {
                if let Some(next) = m.focused() {
                    m.surrender_focus(next);
                }
                if let Some(previous) = focus {
                    m.request_focus(previous);
                }
            }
        });
    }))
}

#[test]
fn a_shrinking_inert_panel_paints_without_covering_the_next_tap() {
    use egui::{
        CentralPanel, Color32, CursorIcon, Event, Modifiers, PointerButton, RawInput, Sense, Shape,
        pos2,
    };

    let ctx = Context::default();
    let rect = Rect::from_center_size(pos2(80., 90.), vec2(14., 12.));
    let id = Id::new("closing child");
    let target = Id::new("underlying action");
    let mut scratch = None;
    let mut taps = 0;
    for pressed in [None, Some(true), Some(false)] {
        let mut events = vec![Event::PointerMoved(rect.center())];
        if let Some(pressed) = pressed {
            events.push(Event::PointerButton {
                pos: rect.center(),
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::SHIFT,
            });
        }
        let frame = ctx.run(
            RawInput {
                events,
                modifiers: Modifiers::SHIFT,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let hit = ui.interact(rect, target, Sense::click());
                    taps += usize::from(hit.clicked());
                    hit.request_focus();
                    ctx.set_cursor_icon(CursorIcon::PointingHand);
                    ctx.input_mut(|i| i.smooth_scroll_delta = vec2(0., 8.));
                    paint_inert_popup(ui.painter(), id, rect, |panel| {
                        scratch = Some(panel.layer_id());
                        let row = panel.allocate_response(rect.size(), Sense::click());
                        assert!(!row.enabled() && !row.contains_pointer());
                        panel.input(|i| {
                            assert!(i.events.is_empty() && i.raw.events.is_empty());
                            assert_eq!(i.modifiers, Modifiers::NONE);
                            assert_eq!(i.smooth_scroll_delta, egui::Vec2::ZERO);
                            assert!(i.pointer.hover_pos().is_none());
                        });
                        row.request_focus();
                        panel.ctx().set_cursor_icon(CursorIcon::Grabbing);
                        panel.painter().rect_filled(rect, 0., Color32::GREEN);
                        panel.close();
                    });
                    assert!(!ui.should_close());
                    assert_eq!(ctx.memory(|m| m.focused()), Some(target));
                    assert_eq!(ctx.output(|o| o.cursor_icon), CursorIcon::PointingHand);
                    ctx.input(|i| {
                        assert_eq!(i.pointer.hover_pos(), Some(rect.center()));
                        assert_eq!(i.modifiers, Modifiers::SHIFT);
                        assert_eq!(i.smooth_scroll_delta, vec2(0., 8.));
                    });
                });
            },
        );
        assert!(frame.shapes.iter().any(|s| {
            matches!(&s.shape, Shape::Rect(r) if r.rect == rect && r.fill == Color32::GREEN)
        }));
    }
    assert_eq!(taps, 1);
    let layer = scratch.unwrap();
    assert!(ctx.layer_transform_to_global(layer).is_some());
    let _ = ctx.run(Default::default(), |_| {});
    assert!(ctx.layer_transform_to_global(layer).is_none());
}
