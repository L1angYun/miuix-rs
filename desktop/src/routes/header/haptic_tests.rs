// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{CentralPanel, Context, Event, Frame, PointerButton, Pos2, RawInput, pos2};
use miuix::{ScrollBoundary, set_scroll_end_haptic, take_haptic_events};

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    }
}

#[test]
fn a_real_hidden_scrollbar_list_reports_one_boundary_per_fling_when_enabled() {
    for enabled in [true, false] {
        let ctx = Context::default();
        let mut events = Vec::new();
        let mut frame = |input| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 600.))),
                    events: input,
                    ..Default::default()
                },
                |ctx| {
                    set_scroll_end_haptic(ctx, enabled);
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        let key = Id::new("test-title");
                        let mut title = ui
                            .data(|d| d.get_temp::<TitleMotion>(key))
                            .unwrap_or_default();
                        let offset = title.offset(ui, 0., false);
                        let mut out = ScrollArea::vertical()
                            .vertical_scroll_offset(offset)
                            .auto_shrink([false, false])
                            .scroll_bar_visibility(
                                egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                            )
                            .show(ui, |list| {
                                list.set_min_height(900.);
                                false
                            });
                        title.finish(ui, key, &mut out, offset, [0., 0.], &[]);
                    });
                },
            );
            events.extend(take_haptic_events(&ctx));
        };
        let start = pos2(120., 500.);
        let end = pos2(120., 320.);
        frame(vec![]);
        frame(vec![Event::PointerMoved(start)]);
        frame(vec![button(start, true)]);
        frame(vec![Event::PointerMoved(start.lerp(end, 0.5))]);
        frame(vec![Event::PointerMoved(end)]);
        frame(vec![button(end, false)]);
        for _ in 0..20 {
            frame(vec![]);
        }
        assert_eq!(events.len(), usize::from(enabled));
        if enabled {
            assert_eq!(events[0].boundary, Some(ScrollBoundary::Bottom));
        }
    }
}
