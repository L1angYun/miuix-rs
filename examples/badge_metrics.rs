// SPDX-License-Identifier: GPL-3.0-only
//! Standalone Windows probe. Run with "cargo run --locked --example badge_metrics".
//! MIUIX_REFERENCE_FONTS matches DesktopReference.kt. --zero adds the literal 0.
//! --mask appends one hex A8 row per badge scanline, separated by slashes.
//! No renderer or window is required. A fallback font would invalidate this comparison.

use miuix::{
    Badge,
    egui::{self, Color32, Context, FontDefinitions, ImageData, Rect, Shape, pos2},
    typography::{self, FontWeight, MeshLabels},
};
use std::{collections::BTreeMap, env, fmt::Write, fs, io, path::PathBuf};

fn reference_fonts() -> io::Result<FontDefinitions> {
    let directory = env::var_os("MIUIX_REFERENCE_FONTS")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("C:/Windows/Fonts"));
    let file = directory.join("MiSans-Medium.ttf");
    eprintln!("Reference face: {}", file.display());
    let data = typography::font_from_bytes(fs::read(file)?, 0)
        .ok_or_else(|| io::Error::other("invalid MiSans-Medium.ttf"))?;
    let mut fonts = FontDefinitions::default();
    let name = "MiSans-Medium".to_owned();
    fonts.font_data.insert(name.clone(), data.into());
    for weight in [FontWeight::Normal, FontWeight::Medium] {
        fonts.families.insert(weight.family(), vec![name.clone()]);
    }
    Ok(fonts)
}

#[derive(Default)]
struct Ink {
    pixels: BTreeMap<(i32, i32), u8>,
    font_px: f32,
    lines: usize,
}

impl Ink {
    // The desktop atlas emits one screen-aligned quad per glyph, at one texel
    // per screen pixel. Resolve its actual texture upload, not the galley box.
    fn read(out: &egui::FullOutput, labels: &MeshLabels, label: &str, badge: Rect) -> Self {
        let d = out.pixels_per_point;
        let mut ink = Self::default();
        for shape in &out.shapes {
            let Shape::Mesh(mesh) = &shape.shape else {
                continue;
            };
            let Some(line) = labels.get(mesh) else {
                continue;
            };
            assert_eq!(line.text(), label);
            assert!(shape.clip_rect.contains_rect(mesh.calc_bounds()));
            ink.lines = line.rows.len();
            ink.font_px = line.job.sections[0].format.font_id.size * d;
            let (id, upload) = out
                .textures_delta
                .set
                .iter()
                .rev()
                .find(|(id, _)| *id == mesh.texture_id)
                .expect("missing first-pass glyph upload");
            assert!(upload.pos.is_none(), "unexpected partial upload for {id:?}");
            let ImageData::Color(page) = &upload.image;
            assert_eq!(mesh.vertices.len() % 4, 0);
            for quad in mesh.vertices.as_chunks::<4>().0 {
                assert!(quad.iter().all(|v| v.color == Color32::WHITE));
                let offset = (quad[0].pos - badge.min) * d;
                let texels = egui::vec2(page.width() as f32, page.height() as f32);
                let origin = quad[0].uv.to_vec2() * texels;
                let extent = (quad[3].uv - quad[0].uv) * texels;
                let screen = (quad[3].pos - quad[0].pos) * d;
                assert!((extent - screen).length() < 0.01, "scaled glyph");
                assert!((offset - offset.round()).length() < 0.01, "subpixel tile");
                for y in 0..extent.y.round() as usize {
                    for x in 0..extent.x.round() as usize {
                        let a = page
                            [(origin.x.round() as usize + x, origin.y.round() as usize + y)]
                            .a();
                        if a == 0 {
                            continue;
                        }
                        let xy = (
                            offset.x.round() as i32 + x as i32,
                            offset.y.round() as i32 + y as i32,
                        );
                        let dst = ink.pixels.entry(xy).or_default();
                        let remaining = u32::from(*dst) * u32::from(255 - a);
                        *dst = a + ((remaining + 127) / 255) as u8;
                    }
                }
            }
        }
        assert_eq!(
            ink.pixels.is_empty(),
            label == "dot",
            "expected Windows MiSans text-atlas output for {label}, check face and platform"
        );
        ink
    }

    fn columns(&self, width: i32, height: i32, mask: bool) -> String {
        // White glyphs over opaque black. A8 equals the red channel before
        // display color management. Right and bottom edges are exclusive.
        let mut bounds = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
        let mut count = 0;
        let mut outside = 0;
        for (&(x, y), &alpha) in &self.pixels {
            if !(0..width).contains(&x) || !(0..height).contains(&y) {
                outside += 1;
                continue;
            }
            if alpha >= 128 {
                count += 1;
                bounds[0] = bounds[0].min(x);
                bounds[1] = bounds[1].min(y);
                bounds[2] = bounds[2].max(x + 1);
                bounds[3] = bounds[3].max(y + 1);
            }
        }
        let [l, t, r, b] = if count == 0 { [0; 4] } else { bounds };
        let mut text = format!(
            "{l}\t{t}\t{r}\t{b}\t{count}\t{:.3}\t{}\t{outside}",
            self.font_px, self.lines
        );
        if mask {
            text.push('\t');
            for y in 0..height {
                if y != 0 {
                    text.push('/');
                }
                for x in 0..width {
                    let a = self.pixels.get(&(x, y)).copied().unwrap_or(0);
                    write!(&mut text, "{a:02x}").unwrap();
                }
            }
        }
        text
    }
}

fn measure(fonts: &FontDefinitions, d: f32, scale: f32, label: &str, mask: bool) {
    // A new context per row yields a complete glyph upload on every sample.
    let ctx = Context::default();
    ctx.set_fonts(fonts.clone());
    typography::set_platform_metrics(&ctx, true);
    let mut input = egui::RawInput {
        screen_rect: Some(Rect::from_min_max(pos2(0., 0.), pos2(192., 120.))),
        ..Default::default()
    };
    input
        .viewports
        .get_mut(&egui::ViewportId::ROOT)
        .unwrap()
        .native_pixels_per_point = Some(d);
    let mut rects = None;
    let (out, labels) = MeshLabels::capture(|| {
        ctx.run(input, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.inner_margin(24))
                .show(ctx, |ui| {
                    assert!(typography::uses_platform_metrics(ui));
                    let badge = if label == "dot" {
                        Badge::dot()
                    } else {
                        Badge::new(label)
                    }
                    .font_scale(scale)
                    .container_color(Color32::BLACK)
                    .content_color(Color32::WHITE);
                    let primary = ui.add(badge).rect;
                    // Measure both placement paths without adding their text to the paint list.
                    let geometry = ui.new_child(egui::UiBuilder::new().invisible());
                    let side = (25. * d).round() / d;
                    let anchor = Rect::from_min_size(pos2(64., 48.), egui::Vec2::splat(side));
                    let free = badge.paint_on(&geometry, anchor);
                    let limited = badge.bounds(anchor).paint_on(&geometry, anchor);
                    rects = Some((primary, anchor, free, limited));
                });
        })
    });
    assert_eq!(out.pixels_per_point, d);
    let (badge, anchor, free, limited) = rects.unwrap();
    let px = |v: f32| (v * d).round() as i32;
    let (w, h) = (px(badge.width()), px(badge.height()));
    for r in [free, limited] {
        assert_eq!((px(r.width()), px(r.height())), (w, h));
    }
    let ink = Ink::read(&out, &labels, label, badge);
    let a = free.min - anchor.min;
    let b = limited.min - anchor.min;
    println!(
        "{d:?}\t{scale:?}\t{label}\t{w}\t{h}\t{}\t{}\t{}\t{}\t{}\t{}",
        ink.columns(w, h, mask),
        px(anchor.width()),
        px(a.x),
        px(a.y),
        px(b.x),
        px(b.y)
    );
}

fn main() -> io::Result<()> {
    let fonts = reference_fonts()?;
    let mask = env::args().any(|arg| arg == "--mask");
    let zero = env::args().any(|arg| arg == "--zero");
    println!(
        "density\tfontScale\tlabel\twidthPx\theightPx\tinkLeftPx\tinkTopPx\tinkRightPx\tinkBottomPx\tinkCount\tfontPx\tlines\toutsidePx{}\tanchorPx\tfreeXPx\tfreeYPx\tboundedXPx\tboundedYPx",
        if mask { "\tmaskA8" } else { "" }
    );
    for d in [1., 1.75, 2.] {
        for scale in [1., 1.2, 2.] {
            for label in ["dot", "1", "88", "99+", "0"] {
                if label != "0" || zero {
                    measure(&fonts, d, scale, label, mask);
                }
            }
        }
    }
    Ok(())
}
