// SPDX-License-Identifier: GPL-3.0-only

use super::{SwatchGrid, copy_cell};
use egui::{
    CentralPanel, Context, Event, Frame, Modifiers, OutputCommand, PointerButton, Pos2, RawInput,
    Rect, pos2, vec2,
};

#[test]
fn swatch_insets_and_last_row_remain_physical_pixels_at_fractional_scale() {
    for density in [1.0, 1.25, 1.5, 1.75, 2.0] {
        let grid = SwatchGrid::new(density);
        for width in [167., 405., 679., 680., 901.] {
            let card = Rect::from_min_size(Pos2::ZERO, vec2(width / density, grid.height(52)));
            let px = |v: f32| (v * density).round();
            let pad = (16. * density).round();
            let row = (101. * density).round();
            for i in 0..26 {
                let a = grid.cell(card, i * 2);
                let b = grid.cell(card, i * 2 + 1);
                assert_eq!(px(a.left()), pad);
                assert_eq!(px(b.right()), width - pad);
                assert_eq!(px(b.left() - a.right()), pad);
                assert_eq!(px(a.height()), row);
                assert_eq!(px(a.top()), pad + i as f32 * (row + pad));
                assert_eq!(a.top(), b.top());
                assert_eq!(a.bottom(), b.bottom());
            }
            assert_eq!(px(card.bottom() - grid.cell(card, 51).bottom()), pad);
            assert_eq!(grid.height(51), grid.height(52));
        }
    }
}

#[test]
fn swatches_do_not_invert_or_escape_a_narrow_card() {
    for width in [0., 0.5, 3., 14., 32., 63.] {
        for scale in [1., 1.25, 1.75, 2.] {
            let grid = SwatchGrid::new(scale);
            let card = Rect::from_min_size(pos2(4., 6.), vec2(width, grid.height(2)));
            for i in 0..2 {
                let cell = grid.cell(card, i);
                assert!(cell.width() >= 0.);
                assert!(cell.left() >= card.left() && cell.right() <= card.right() + 0.001);
            }
        }
    }
}

#[test]
fn hovering_and_pressing_a_swatch_leave_its_color_untouched_and_copy_once() {
    let ctx = Context::default();
    let pos = pos2(30., 50.);
    let button = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let frame = |events: Vec<Event>| {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(360., 640.))),
            events,
            ..Default::default()
        };
        let mut copied = None;
        let mut paint_count = 0;
        let result = ctx.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let layer = ui.layer_id();
                let count =
                    || ctx.graphics(|g| g.get(layer).map_or(0, |list| list.all_entries().count()));
                let before = count();
                copy_cell(
                    ui,
                    Rect::from_min_size(Pos2::ZERO, vec2(160., 102.)),
                    0,
                    "#FFFFAB00",
                    &mut copied,
                );
                paint_count = count() - before;
            });
        });
        let copies = result
            .platform_output
            .commands
            .iter()
            .filter(|c| matches!(c, OutputCommand::CopyText(t) if t == "#FFFFAB00"))
            .count();
        (paint_count, copied, copies)
    };
    let _ = frame(vec![]);
    assert_eq!(frame(vec![Event::PointerMoved(pos)]), (0, None, 0));
    assert_eq!(frame(vec![button(true)]), (0, None, 0));
    assert_eq!(
        frame(vec![button(false)]),
        (0, Some("Copied \"#FFFFAB00\"".into()), 1)
    );
    assert_eq!(frame(vec![]), (0, None, 0));
}
