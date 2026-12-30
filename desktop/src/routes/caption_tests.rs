// SPDX-License-Identifier: GPL-3.0-only

use crate::{caption, demo::Demo, events::Input, gallery::Gallery};
use egui::{Context, Event, PointerButton, Shape, pos2};
use miuix::{MIUIX_CAPTION_BAR_HEIGHT, WindowAction, typography::MeshLabels};

#[test]
fn native_dialog_tracks_caption_dpi_and_returns_the_close_button_after_exit() {
    let ctx = Context::default();
    let mut gallery = Gallery::new(&ctx, false);
    let mut demo = Demo::new(0, false, false);
    demo.routes.open("Dialog").unwrap();
    gallery.demo = Some(demo);
    let mut input = Input::default();
    let mut frame = |captioned: bool, native: f32, zoom: f32, events| {
        let size = [
            (520. * native).round() as u32,
            (1060. * native).round() as u32,
        ];
        let time = ctx.cumulative_frame_nr() as f64 * 0.1;
        let mut raw = input.take_zoomed(&ctx, size, native, time, zoom);
        raw.events = events;
        let mut action = None;
        let (output, labels) = MeshLabels::capture(|| {
            ctx.run(raw, |ctx| {
                if captioned {
                    action = caption::show(ctx, &mut gallery, false).or(action);
                } else {
                    gallery.show(ctx);
                }
            })
        });
        let window = miuix::take_window_popup(&ctx);
        let trigger =
            super::snapshots::targets(&output, &labels, "Standard dialog in a separate window")
                .next();
        let mut client = ctx.screen_rect();
        if captioned {
            let strip =
                egui::containers::panel::PanelState::load(&ctx, egui::Id::new("title-space"))
                    .unwrap()
                    .rect;
            let expected = (MIUIX_CAPTION_BAR_HEIGHT * native).round();
            assert!((strip.height() * output.pixels_per_point - expected).abs() < 0.05);
            client.min.y = strip.bottom();
        }
        let scrim = output.shapes.iter().any(|s| {
            matches!(&s.shape, Shape::Rect(r)
                if r.rect == client && s.clip_rect == client && (1..255).contains(&r.fill.a()))
        });
        (trigger, window, scrim, action)
    };
    let down = |pos, pressed| {
        vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: Default::default(),
            },
        ]
    };
    for _ in 0..8 {
        frame(true, 1.5, 1., vec![]);
    }
    let trigger = frame(true, 1.5, 1., vec![])
        .0
        .expect("window dialog trigger");
    frame(true, 1.5, 1., vec![Event::PointerMoved(trigger)]);
    frame(true, 1.5, 1., down(trigger, true));
    assert!(frame(true, 1.5, 1., down(trigger, false)).1);
    for _ in 0..8 {
        frame(true, 1.5, 1., vec![]);
    }
    // Fullscreen removes the title strip. Neither mode change nor a new
    // density may reset the launcher's id or retain the old scrim clip.
    for (captioned, native, zoom) in [(true, 1.5, 1.), (false, 1.5, 1.), (true, 1.25, 1.25)] {
        let (_, window, scrim, _) = frame(captioned, native, zoom, vec![]);
        assert!(
            window && scrim,
            "caption={captioned}, native={native}, zoom={zoom}"
        );
    }
    let close = pos2(520. - 24., 16.) / 1.25;
    frame(true, 1.25, 1.25, vec![Event::PointerMoved(close)]);
    for pressed in [true, false] {
        let (_, _, _, action) = frame(true, 1.25, 1.25, down(close, pressed));
        assert_eq!(action, None, "caption stole a popup dismissal");
    }
    for _ in 0..10 {
        frame(true, 1.25, 1.25, vec![]);
    }
    assert!(!frame(true, 1.25, 1.25, vec![]).1);
    frame(true, 1.25, 1.25, down(close, true));
    assert_eq!(
        frame(true, 1.25, 1.25, down(close, false)).3,
        Some(WindowAction::Close)
    );
}
