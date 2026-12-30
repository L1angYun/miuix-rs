// SPDX-License-Identifier: GPL-3.0-only
//! Measure BadgeMetrics.kt's two actual GlassNavigationBar destinations.
//! cargo run --locked --example glass_badge_metrics -- --details

use miuix::{
    Badge, Colors, GlassNavigationBar, Symbol,
    egui::{self, Align, Color32, Context, FontDefinitions, Layout, Rect, Shape, pos2, vec2},
    symbols,
    typography::{self, FontWeight},
};
use std::{cell::Cell, env, fs, io, path::PathBuf};

// Distinguish logical items by paint tag even when their visual order reverses.
const TAGS: [Color32; 2] = [Color32::from_rgb(201, 3, 7), Color32::from_rgb(207, 7, 3)];
const SLOTS: [(&str, &str); 2] = [("first", "1"), ("last", "99+")];

fn reference_fonts() -> io::Result<FontDefinitions> {
    let path = env::var_os("MIUIX_REFERENCE_FONTS")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("C:/Windows/Fonts"))
        .join("MiSans-Medium.ttf");
    eprintln!("Reference face: {}", path.display());
    let data = typography::font_from_bytes(fs::read(path)?, 0)
        .ok_or_else(|| io::Error::other("invalid MiSans-Medium.ttf"))?;
    let mut fonts = FontDefinitions::default();
    let name = "MiSans-Medium".to_owned();
    fonts.font_data.insert(name.clone(), data.into());
    for weight in [FontWeight::Normal, FontWeight::Medium] {
        fonts.families.insert(weight.family(), vec![name.clone()]);
    }
    Ok(fonts)
}

struct Sample {
    bar: Rect,
    icons: [Rect; 2],
    badges: [Rect; 2],
    scissors: [Rect; 2],
}

fn frame(ctx: &Context, d: f32, scale: f32, rtl: bool, tick: u32, clip_top: f32) -> Sample {
    let screen = Rect::from_min_size(pos2(0., 0.), vec2(220., 120.));
    let mut input = egui::RawInput {
        screen_rect: Some(screen),
        time: Some(f64::from(tick) / 60.),
        ..Default::default()
    };
    input
        .viewports
        .entry(input.viewport_id)
        .or_default()
        .native_pixels_per_point = Some(d);
    let mut bar = Rect::NOTHING;
    let icons = [Cell::new(Rect::NOTHING), Cell::new(Rect::NOTHING)];
    let out = ctx.run(input, |ctx| {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let flow = Layout::bottom_up(if rtl { Align::Max } else { Align::Min });
                ui.with_layout(flow, |ui| {
                    assert_eq!(ui.layout().prefer_right_to_left(), rtl);
                    ui.shrink_clip_rect(Rect::from_min_max(pos2(0., clip_top), screen.max));
                    let mut selected = 0;
                    let nav = GlassNavigationBar::new(&mut selected, &["Home", "Settings"])
                        .default_window_insets_padding(false)
                        .edge_stroke(None)
                        .shadow_style(None)
                        .font_scale(scale)
                        .icon_painter(|p, i, rect, tint, _| {
                            icons[i].set(rect);
                            Symbol::Search.paint_vector(p, rect, tint);
                        })
                        .badge(0, Badge::new(SLOTS[0].1).container_color(TAGS[0]))
                        .badge(1, Badge::new(SLOTS[1].1).container_color(TAGS[1]));
                    bar = ui.add(nav).rect;
                });
            });
    });
    assert_eq!(out.pixels_per_point, d);
    assert!((bar.bottom() - screen.bottom()).abs() * d < 0.1);
    let icons = icons.map(Cell::into_inner);
    assert!(icons.iter().all(Rect::is_positive));
    let mut sample = Sample {
        bar,
        icons,
        badges: [Rect::NOTHING; 2],
        scissors: [Rect::NOTHING; 2],
    };
    for (i, tag) in TAGS.into_iter().enumerate() {
        let mut matches = out.shapes.iter().filter_map(|entry| match &entry.shape {
            Shape::Path(path) if path.fill == tag => {
                Some((Rect::from_points(&path.points), entry.clip_rect))
            }
            _ => None,
        });
        // As with onGloballyPositioned, take the full layout extent. A
        // scissor affects visible paint only. Never replace it with ink bounds.
        (sample.badges[i], sample.scissors[i]) = matches.next().expect("missing native badge path");
        assert!(
            matches.next().is_none(),
            "ambiguous badge path for {d} {scale} {rtl} {i}"
        );
    }
    sample
}

fn measure(fonts: &FontDefinitions, d: f32, scale: f32, rtl: bool, details: bool) {
    let ctx = Context::default();
    ctx.set_fonts(fonts.clone());
    Colors::fixed(false).apply(&ctx);
    typography::set_platform_metrics(&ctx, true);
    symbols::set_desktop_coverage(&ctx, true);
    for tick in 0..3 {
        frame(&ctx, d, scale, rtl, tick, 0.);
    }
    let full = frame(&ctx, d, scale, rtl, 3, 0.);
    let px = |value: f32| (value * d).round() as i32;
    let crop = px(full.badges[0].center().y);
    let clipped = frame(&ctx, d, scale, rtl, 4, crop as f32 / d);
    let bar = full.bar;
    let edges = |r: Rect| {
        [
            px(r.left()) - px(bar.left()),
            px(r.top()) - px(bar.top()),
            px(r.right()) - px(bar.left()),
            px(r.bottom()) - px(bar.top()),
        ]
    };
    assert_eq!(edges(bar), edges(clipped.bar));
    let direction = if rtl { "Rtl" } else { "Ltr" };
    for (i, (slot, label)) in SLOTS.into_iter().enumerate() {
        let badge = full.badges[i];
        assert_eq!(
            edges(badge),
            edges(clipped.badges[i]),
            "parent clip moved {slot}"
        );
        assert_eq!(edges(full.icons[i]), edges(clipped.icons[i]));
        let [l, t, r, b] = edges(badge);
        let crop_y = crop - px(bar.top());
        assert!(t < crop_y && crop_y < b);
        assert_eq!(edges(badge.intersect(full.scissors[i])), [l, t, r, b]);
        assert_eq!(
            edges(badge.intersect(clipped.scissors[i])),
            [l, crop_y, r, b]
        );
        let (w, h) = (px(bar.width()), px(bar.height()));
        print!("{d:?}\t{scale:?}\t{direction}\t{slot}\t{label}\t{w}\t{h}\t{l}\t{t}\t{r}\t{b}");
        if details {
            let [il, it, ir, ib] = edges(full.icons[i]);
            let cut = edges(badge.intersect(clipped.scissors[i]))[1] - t;
            print!("\t{il}\t{it}\t{ir}\t{ib}\t{crop_y}\t{cut}");
        }
        println!();
    }
}

fn main() -> io::Result<()> {
    let fonts = reference_fonts()?;
    let details = env::args().any(|arg| arg == "--details");
    print!(
        "density\tfontScale\tdirection\tslot\tlabel\tbarWidthPx\tbarHeightPx\tleftPx\ttopPx\trightPx\tbottomPx"
    );
    if details {
        print!("\ticonLeftPx\ticonTopPx\ticonRightPx\ticonBottomPx\tcropTopPx\tcropCutPx");
    }
    println!();
    for d in [1., 1.75, 2.] {
        for scale in [1., 1.2, 2.] {
            for rtl in [false, true] {
                measure(&fonts, d, scale, rtl, details);
            }
        }
    }
    Ok(())
}
