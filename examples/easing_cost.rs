// SPDX-License-Identifier: GPL-3.0-only
//! Headless release probe of the linked miuix easing curve and NavigationBar.
//! Run with cargo run --release --locked --example easing_cost.
//! Pass -- --audit for f32 samples. See tools/EASING_BENCH.md for paired runs.

use miuix::{
    NavigationBar, NavigationBarDisplayMode,
    egui::{CentralPanel, Context, Frame, RawInput, lerp},
    fast_out_slow_in,
    glass::{GlassEasing, GlassTween},
};
use std::{cell::Cell, hint::black_box, time::Instant};

const BATCHES: usize = 9;
const WARMUP: usize = 2;
const LANES: usize = 32768;

fn clock(n: u64, hz: u64) -> f64 {
    ((n * 1_000_000_000 + hz / 2) / hz) as f64 / 1e9
}

fn digest(state: &mut u64, value: u32) {
    *state = (*state ^ u64::from(value)).wrapping_mul(0x100000001b3);
}

fn hash(values: impl Iterator<Item = f32>) -> u64 {
    let mut state = 0xcbf29ce484222325;
    for value in values {
        assert!(value.is_finite());
        digest(&mut state, value.to_bits());
    }
    state
}

// Describe branches once outside the hot loop. A missing input denotes a caller
// that has already reached its target and bypasses the easing function entirely.
fn bench<T, const N: usize>(
    name: &str,
    inputs: &[T],
    describe: impl Fn(&T) -> [Option<f32>; N],
    evaluate: impl Fn(&T) -> [f32; N],
) {
    let mut input_hash = 0xcbf29ce484222325;
    let (mut calls, mut exits) = (0usize, 0usize);
    for item in inputs {
        for value in describe(item) {
            digest(&mut input_hash, value.map_or(u32::MAX, f32::to_bits));
            if let Some(x) = value {
                calls += 1;
                exits += usize::from(x <= 0. || x >= 1.);
            }
        }
    }
    let passes = LANES.div_ceil(inputs.len() * N);
    let groups = passes * inputs.len();
    let mut out = vec![[0.; N]; inputs.len()];
    let mut expected = None;
    for batch in 0..WARMUP + BATCHES {
        let start = Instant::now();
        for _ in 0..passes {
            for (sample, slot) in black_box(inputs).iter().zip(&mut out) {
                *slot = evaluate(sample);
            }
            black_box(out.as_slice());
        }
        let elapsed = start.elapsed().as_nanos();
        let signature = hash(out.iter().flatten().copied());
        assert_eq!(*expected.get_or_insert(signature), signature);
        if batch >= WARMUP {
            println!(
                "{name},{},{groups},{N},{},{},{input_hash:016x},{signature:016x},,{elapsed}",
                batch - WARMUP,
                calls * passes,
                exits * passes
            );
        }
    }
}

fn scalar(name: &str, inputs: &[f32], f: impl Fn(f32) -> f32) {
    bench(name, inputs, |&x| [Some(x)], |&x| [f(x)]);
}

fn shuffled() -> Vec<f32> {
    let mut values: Vec<_> = (0..4096).map(|i| (i as f32 + 0.5) / 4096.).collect();
    let mut seed = 0x71967c21u32;
    for i in (1..values.len()).rev() {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        values.swap(i, seed as usize % (i + 1));
    }
    values
}

fn scalars() {
    let values = shuffled();
    scalar("active", &values, fast_out_slow_in);
    // Same active inputs and outputs, but with dynamic dispatch like a press curve.
    let callback = black_box(fast_out_slow_in as fn(f32) -> f32);
    scalar("callback", &values, callback);
    let branch: Vec<_> = values
        .iter()
        .map(|&x| match ((x * 4096.) as usize) % 4 {
            0 => 0.,
            1 => 1.,
            _ => x,
        })
        .collect();
    scalar("mixed_branch", &branch, fast_out_slow_in);
    let exits: Vec<_> = (0..4096).map(|i| (i % 2) as f32).collect();
    scalar("endpoints", &exits, fast_out_slow_in);
    for (hz, name) in [(60, "nav60"), (90, "nav90"), (120, "nav120")] {
        let fractions: Vec<_> = (0..=hz * 3 / 10)
            .map(|n| ((clock(n, hz) / 0.3) as f32).clamp(0., 1.))
            .collect();
        scalar(name, &fractions, fast_out_slow_in);
    }
}

// Model a caption plus five (label, icon-top) pairs. Three labels and their
// positions stay fixed. Up to five calls reach the curve in each frame.
// Match BarTween::at, including the f64 time division before the f32 clamp.
#[derive(Clone, Copy)]
struct Track {
    from: f32,
    to: f32,
    start: f64,
}

impl Track {
    fn fraction(self, now: f64) -> f32 {
        (((now - self.start) / 0.3) as f32).clamp(0., 1.)
    }
    fn at(self, now: f64) -> f32 {
        if self.from == self.to {
            return self.to;
        }
        lerp(self.from..=self.to, fast_out_slow_in(self.fraction(now)))
    }
}

fn grouped() {
    let tracks: [Track; 11] = std::array::from_fn(|i| {
        let (from, to) = match i {
            0 => (4., 16.),
            1 => (1., 0.),
            2 => (8., 15.),
            3 => (0., 1.),
            4 => (15., 8.),
            _ if i % 2 == 1 => (0., 0.),
            _ => (15., 15.),
        };
        Track {
            from,
            to,
            start: if i == 0 { 0. } else { clock(1, 120) },
        }
    });
    let nav: Vec<_> = (0..=37)
        .map(|n| {
            let mut group = tracks;
            // Retire the caption once the 300 ms sample has reached the target.
            // Item motion begins on the next display frame.
            if n == 37 {
                group[0].from = group[0].to;
            }
            (clock(n, 120), group)
        })
        .collect();
    bench(
        "nav11",
        &nav,
        |&(now, group)| group.map(|track| (track.from != track.to).then(|| track.fraction(now))),
        |&(now, group)| group.map(|track| track.at(now)),
    );

    // The sheet first restores its position, then its scrim. Both functions
    // sample the clock while the other lane is at an endpoint.
    let sheet: Vec<_> = (0..=36).map(|n| clock(n, 120) as f32).collect();
    let fractions = |elapsed: f32| {
        [
            (elapsed / 0.15).min(1.),
            ((elapsed - 0.15) / 0.15).clamp(0., 1.),
        ]
    };
    bench(
        "sheet2",
        &sheet,
        |&elapsed| fractions(elapsed).map(Some),
        |&elapsed| {
            let [slide, dim] = fractions(elapsed);
            [
                180. * (1. - fast_out_slow_in(slide)),
                1. - 0.75 * (1. - fast_out_slow_in(dim)),
            ]
        },
    );

    let tween = GlassTween {
        duration_ms: 160,
        delay_ms: 20,
        easing: GlassEasing::Linear,
    };
    let times: Vec<_> = (0..=24)
        .map(|n| (clock(n, 120) * 1e9).round() as u64)
        .collect();
    let callback = black_box(fast_out_slow_in as fn(f32) -> f32);
    bench(
        "press",
        &times,
        |&ns| [(20_000_000 < ns && ns < 180_000_000).then(|| tween.progress(ns as f64 * 1e-9))],
        |&ns| {
            [if ns >= 180_000_000 {
                0.9
            } else if ns <= 20_000_000 {
                1.
            } else {
                let t = tween.progress(ns as f64 * 1e-9);
                1. + (0.9 - 1.) * callback(t)
            }]
        },
    );
}

// Public reproduction of selected_label_retargets_during_compaction_at_90_hz.
// This includes widget layout and egui, so do not infer a curve-call count.
fn render(ctx: &Context, n: u64) -> f32 {
    let (active, inset) = match n {
        3 => (0, 32.),
        4..=10 => (2, 4.),
        11..=13 => (0, 0.),
        14..=18 => (1, 22.),
        _ => (2, 32.),
    };
    let mut offset = f32::NAN;
    let _ = ctx.run(
        RawInput {
            time: Some(clock(n, 90)),
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let mut selected = active;
                let top = Cell::new(f32::NAN);
                let bar = NavigationBar::new(&mut selected, &["A", "B", "C"])
                    .mode(NavigationBarDisplayMode::IconWithSelectedLabel)
                    .show_divider(false)
                    .bottom_inset(inset)
                    .icon_painter(|_, index, bounds, _, _| {
                        if index == 1 {
                            top.set(bounds.top());
                        }
                    });
                let bounds = ui.add(bar).rect;
                offset = top.get() - bounds.top();
            });
        },
    );
    offset
}

fn widget() {
    let mut expected = None;
    for batch in 0..WARMUP + BATCHES {
        let ctx = Context::default();
        let _ = render(&ctx, 3);
        let mut points = [0.; 19];
        let start = Instant::now();
        for (n, slot) in (4..=22).zip(&mut points) {
            *slot = render(&ctx, n);
        }
        let elapsed = start.elapsed().as_nanos();
        let signature = hash(points.into_iter());
        assert_eq!(*expected.get_or_insert(signature), signature);
        if batch >= WARMUP {
            println!(
                "widget90,{},19,,,,frames3to22,{signature:016x},{},{elapsed}",
                batch - WARMUP,
                points[18]
            );
        }
    }
}

fn audit() {
    println!("x_bits,y_bits");
    for x in [
        -1.,
        -0.,
        0.,
        f32::from_bits(1),
        f32::EPSILON,
        f32::from_bits(1f32.to_bits() - 1),
        1.,
        2.,
    ]
    .into_iter()
    .chain((1..4096).map(|n| n as f32 / 4096.))
    {
        let y = fast_out_slow_in(black_box(x));
        assert!(y.is_finite());
        if x <= 0. || x >= 1. {
            assert_eq!(x.to_bits(), y.to_bits());
        }
        println!("{:08x},{:08x}", x.to_bits(), y.to_bits());
    }
}

fn main() -> Result<(), &'static str> {
    if cfg!(debug_assertions) {
        return Err("build easing_cost with --release");
    }
    let mut args = std::env::args_os().skip(1);
    match (args.next(), args.next()) {
        (None, None) => {
            println!("case,batch,groups,lanes,calls,exits,input,output,icon_y,elapsed_ns");
            scalars();
            grouped();
            widget();
        }
        (Some(flag), None) if flag == "--audit" => audit(),
        _ => return Err("usage: easing_cost [--audit]"),
    }
    Ok(())
}
