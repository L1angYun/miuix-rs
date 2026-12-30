// SPDX-License-Identifier: GPL-3.0-only
//! Physical placement of docked NavigationBar badges at the same frames as
//! NavigationBadgeMetrics.kt. No window, GPU or event injection is needed.
//! --motion runs NavigationBadgeMotion.kt's separate multi-rate trace.

use miuix::{
    Badge, Colors, NavigationBar, NavigationBarDisplayMode as Mode, Symbol,
    egui::{
        self, Align, Color32, Context, FontDefinitions, Layout, Rect, Shape, UiBuilder, pos2, vec2,
    },
    typography::{self, FontWeight},
};
use std::{cell::Cell, env, fs, io, path::PathBuf};

const WIDTH: f32 = 284.;
const HEIGHT: f32 = 104.;
const CAPTIONS: [&str; 5] = ["A", "B", "C", "D", "E"];
const MODES: [Mode; 3] = [
    Mode::IconAndText,
    Mode::IconOnly,
    Mode::IconWithSelectedLabel,
];
const FRAMES: [u32; 9] = [3, 4, 10, 15, 26, 27, 33, 38, 49];
const LANES: [&str; 3] = ["retarget", "insets", "combined"];

fn bottom_px(d: f32, frame: u32) -> i32 {
    match frame {
        4..=10 => (4. * d).round() as i32,
        11..=13 => 0,
        14..=18 => (21. * d).round() as i32 + 1,
        _ => (32. * d).round() as i32,
    }
}

fn fonts() -> io::Result<FontDefinitions> {
    let dir = env::var_os("MIUIX_REFERENCE_FONTS")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("C:/Windows/Fonts"));
    let mut fonts = FontDefinitions::default();
    for (name, weight) in [
        ("MiSans-Medium", FontWeight::Normal),
        ("MiSans-Semibold", FontWeight::Semibold),
        ("MiSans-Bold", FontWeight::Bold),
    ] {
        let file = dir.join(format!("{name}.ttf"));
        let data = typography::font_from_bytes(fs::read(&file)?, 0)
            .ok_or_else(|| io::Error::other(format!("Invalid face {}", file.display())))?;
        fonts.font_data.insert(name.to_owned(), data.into());
        fonts
            .families
            .insert(weight.family(), vec![name.to_owned()]);
    }
    fonts
        .families
        .insert(FontWeight::Medium.family(), vec!["MiSans-Medium".into()]);
    Ok(fonts)
}

fn label(count: usize, i: usize) -> &'static str {
    if i + 1 == count {
        "999+"
    } else {
        ["1", "dot", "88", "99+"][i]
    }
}

#[derive(Clone, Copy)]
struct Case {
    count: usize,
    mode: Mode,
    rtl: bool,
    row: usize,
}

impl Case {
    fn tag(self, i: usize) -> Color32 {
        Color32::from_rgb(
            213,
            (2 * self.row + usize::from(self.rtl)) as u8,
            (30 + i) as u8,
        )
    }

    fn draw(
        self,
        root: &mut egui::Ui,
        scale: f32,
        frame: u32,
        motion: bool,
    ) -> (Rect, Vec<Rect>, usize) {
        let origin = pos2(if self.rtl { WIDTH } else { 0. }, self.row as f32 * HEIGHT);
        let area = Rect::from_min_size(origin, vec2(WIDTH, HEIGHT));
        let layout = Layout::bottom_up(if self.rtl { Align::Max } else { Align::Min });
        let mut ui = root.new_child(
            UiBuilder::new()
                .id_salt((self.row, self.rtl))
                .max_rect(area)
                .layout(layout),
        );
        ui.shrink_clip_rect(area);
        // The three motion rows replace the three ordinary display modes.
        let lane = self.row % LANES.len();
        let mut selected = if motion {
            match (lane, frame) {
                (1, _) | (_, 0..=3 | 11..=13) => 0,
                (_, 14..=18) => self.count / 2,
                _ => self.count - 1,
            }
        } else {
            match frame {
                0..=3 => 0,
                4..=26 => self.count - 1,
                _ => self.count / 2,
            }
        };
        let system = motion && lane != 0;
        let d = ui.pixels_per_point();
        let active = Cell::new(None);
        let cells = [const { Cell::new(Rect::NOTHING) }; 5];
        let mut nav = NavigationBar::new(&mut selected, &CAPTIONS[..self.count])
            .mode(self.mode)
            .show_divider(false)
            .default_window_insets_padding(system)
            .bottom_inset(if system {
                bottom_px(d, frame) as f32 / d
            } else {
                0.
            })
            .font_scale(scale)
            .icon_painter(|p, i, rect, tint, chosen| {
                // Navigation::paint_icon creates a painter at the full hit
                // rect. The parent clip contains every item in this scene.
                cells[i].set(p.clip_rect());
                if chosen {
                    assert!(active.replace(Some(i)).is_none());
                }
                Symbol::Search.paint_vector(p, rect, tint);
            });
        for i in 0..self.count {
            let badge = match label(self.count, i) {
                "dot" => Badge::dot(),
                text => Badge::new(text),
            };
            nav = nav.badge(i, badge.container_color(self.tag(i)));
        }
        let bar = ui.add(nav).rect;
        let cells = cells[..self.count].iter().map(Cell::get).collect();
        (bar, cells, active.get().expect("no selected destination"))
    }
}

fn measure(fonts: &FontDefinitions, d: f32, scale: f32, rate: Option<u32>) {
    let ctx = Context::default();
    ctx.set_fonts(fonts.clone());
    typography::set_platform_metrics(&ctx, true);
    Colors::fixed(false).apply(&ctx);
    let screen = Rect::from_min_size(pos2(0., 0.), vec2(2. * WIDTH, 9. * HEIGHT));
    let px = |v: f32| (v * d).round() as i32;
    let hz = u64::from(rate.unwrap_or(60));
    let last = rate.map_or(49, |hz| 22 + 3 * hz / 10);
    for frame in 0..=last {
        let ns = (u64::from(frame) * 1_000_000_000 + hz / 2) / hz;
        let mut input = egui::RawInput {
            screen_rect: Some(screen),
            time: Some(ns as f64 / 1e9),
            predicted_dt: 1. / hz as f32,
            ..Default::default()
        };
        input
            .viewports
            .entry(input.viewport_id)
            .or_default()
            .native_pixels_per_point = Some(d);
        let mut samples = Vec::new();
        let out = ctx.run(input, |ctx| {
            samples.clear();
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    for count in 3..=5 {
                        for (m, mode) in MODES.into_iter().enumerate() {
                            for rtl in [false, true] {
                                let row = (count - 3) * MODES.len() + m;
                                let case = Case {
                                    count,
                                    mode: if rate.is_some() {
                                        Mode::IconWithSelectedLabel
                                    } else {
                                        mode
                                    },
                                    rtl,
                                    row,
                                };
                                samples.push((case, case.draw(ui, scale, frame, rate.is_some())));
                            }
                        }
                    }
                });
        });
        let record = if rate.is_some() {
            frame >= 3
        } else {
            FRAMES.contains(&frame)
        };
        if !record {
            continue;
        }
        assert_eq!(out.pixels_per_point, d);
        for (case, (bar, cells, selected)) in samples {
            let direction = if case.rtl { "Rtl" } else { "Ltr" };
            let (count, mode) = (case.count, case.mode);
            let (w, h) = (px(bar.width()), px(bar.height()));
            let edges = |r: Rect| {
                [
                    px(r.left()) - px(bar.left()),
                    px(r.top()) - px(bar.top()),
                    px(r.right()) - px(bar.left()),
                    px(r.bottom()) - px(bar.top()),
                ]
            };
            for (i, cell) in cells.into_iter().enumerate() {
                let tag = case.tag(i);
                let mut paths = out.shapes.iter().filter_map(|entry| match &entry.shape {
                    Shape::Path(p) if p.fill == tag => {
                        Some((Rect::from_points(&p.points), entry.clip_rect))
                    }
                    _ => None,
                });
                let (badge, clip) = paths.next().expect("missing badge path");
                assert!(paths.next().is_none(), "duplicate badge path");
                assert!(cell.is_positive());
                assert_eq!(edges(clip), edges(cell), "wrong item scissor");
                let name = label(count, i);
                let [il, it, ir, ib] = edges(cell);
                let [l, t, r, b] = edges(badge);
                print!(
                    "{d:?}\t{scale:?}\t{count}\t{mode:?}\t{direction}\t{frame}\t{selected}\t{i}\t{name}\t{w}\t{h}\t{il}\t{it}\t{ir}\t{ib}\t{l}\t{t}\t{r}\t{b}"
                );
                if rate.is_some() {
                    let lane = case.row % LANES.len();
                    let bottom = if lane == 0 { 0 } else { bottom_px(d, frame) };
                    print!("\t{hz}\t{ns}\t{}\t{bottom}", LANES[lane]);
                }
                println!();
            }
        }
    }
}

fn main() -> io::Result<()> {
    let fonts = fonts()?;
    let motion = env::args().any(|s| s == "--motion");
    print!(
        "density\tfontScale\tcount\tmode\tdirection\tframe\tselected\tindex\tlabel\tbarWidthPx\tbarHeightPx\titemLeftPx\titemTopPx\titemRightPx\titemBottomPx\tleftPx\ttopPx\trightPx\tbottomPx"
    );
    if motion {
        println!("\thz\tnanos\tscenario\tsystemBottomPx");
        for hz in [60, 90, 120] {
            for (d, scale) in [(1., 1.), (1.75, 1.), (2., 1.), (1.75, 2.)] {
                measure(&fonts, d, scale, Some(hz));
            }
        }
        return Ok(());
    }
    println!();
    for d in [1., 1.75, 2.] {
        for scale in [1., 1.2, 2.] {
            measure(&fonts, d, scale, None);
        }
    }
    Ok(())
}
