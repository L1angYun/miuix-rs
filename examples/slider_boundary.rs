// SPDX-License-Identifier: GPL-3.0-only
//! Replay SliderBoundaryProbe.kt's taps through the public egui widgets.
//! The argument is slider_boundary.tsv. Write measured coordinates and responses to stdout.

use miuix::{
    RangeSlider, Slider,
    egui::{
        Align, CentralPanel, Context, Event, Frame, Layout, PointerButton, Pos2, RawInput, Rect,
        Vec2, pos2, vec2,
    },
};
use std::{env, fs, io};

fn measure(line: &str) {
    let row: Vec<_> = line.split('\t').collect();
    assert_eq!(row.len(), 13);
    let number = |i: usize| row[i].parse::<f32>().unwrap();
    let vertical = row[1] == "v";
    let pair = row[1] == "range";
    assert!(vertical || pair || row[1] == "h");
    let rtl: bool = row[2].parse().unwrap();
    let reverse = row[3].parse().unwrap();
    let limits = number(4)..=number(5);
    let mut values = [number(6), if pair { number(7) } else { 0. }];
    let steps = row[8].parse().unwrap();
    let marks = [number(9)];
    let threshold = number(10);
    let pos = pos2(number(11), number(12));
    let size = if vertical {
        vec2(28., 128.)
    } else {
        vec2(128., 28.)
    };
    let screen = Rect::from_min_size(Pos2::ZERO, size);
    let layout = if rtl {
        Layout::right_to_left(Align::Min)
    } else {
        Layout::left_to_right(Align::Min)
    };
    let ctx = Context::default();
    let mut callbacks = Vec::new();
    let mut positions = Vec::new();
    let mut measured = Vec2::ZERO;
    for frame in 0..=7 {
        let events = match frame {
            3 => vec![Event::PointerMoved(pos)],
            4 | 5 => vec![Event::PointerButton {
                pos,
                pressed: frame == 4,
                button: PointerButton::Primary,
                modifiers: Default::default(),
            }],
            _ => Vec::new(),
        };
        let input = RawInput {
            screen_rect: Some(screen),
            time: Some(f64::from(frame) / 60.),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let out = ui
                    .with_layout(layout, |ui| {
                        if pair {
                            RangeSlider::new(&mut values, limits.clone())
                                .width(128.)
                                .steps(steps)
                                .key_points(&marks)
                                .magnet_threshold(threshold)
                                .show(ui)
                        } else {
                            let slider = Slider::new(&mut values[0], limits.clone())
                                .width(128.)
                                .steps(steps)
                                .key_points(&marks)
                                .magnet_threshold(threshold)
                                .reverse_direction(reverse);
                            if vertical { slider.vertical() } else { slider }.show(ui)
                        }
                    })
                    .inner;
                let rect = out.response.rect;
                assert_eq!(rect, screen, "{}", row[0]);
                measured = rect.size();
                ui.input(|input| {
                    for event in &input.raw.events {
                        if let Event::PointerButton { pos, pressed, .. } = event {
                            assert_eq!(*pressed, positions.is_empty());
                            positions.push(*pos - rect.min);
                        }
                    }
                });
                // A tap has a single proposal. Do not infer it from the final
                // value: keep changed() and finished as separate observations.
                if out.response.changed() {
                    callbacks.push(if pair {
                        format!(
                            "change:{:08x}:{:08x}",
                            values[0].to_bits(),
                            values[1].to_bits()
                        )
                    } else {
                        format!("change:{:08x}", values[0].to_bits())
                    });
                }
                if out.finished {
                    callbacks.push("finish".to_owned());
                }
            });
        });
    }
    assert_eq!(positions.len(), 2);
    println!(
        "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
        row[0],
        measured.x,
        measured.y,
        positions[0].x,
        positions[0].y,
        positions[1].x,
        positions[1].y,
        callbacks.join(",")
    );
}

fn main() -> io::Result<()> {
    let file = env::args_os().nth(1).expect("expected slider_boundary.tsv");
    let cases = fs::read_to_string(file)?;
    println!("name\tw\th\tdownX\tdownY\tupX\tupY\tevents");
    for line in cases.lines().skip(1) {
        measure(line);
    }
    Ok(())
}
