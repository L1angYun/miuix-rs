// SPDX-License-Identifier: GPL-3.0-only

//! A sample lock screen painted directly by egui. Each ribbon is a triangle
//! strip with a different gradient, clipped by the rounded outline.
use egui::{Align2, Color32, FontId, Mesh, Rect, Sense, Ui, pos2, vec2};
use miuix::Palette;

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let blend = |a: u8, b: u8| (a as f32 * (1. - t) + b as f32 * t).round() as u8;
    Color32::from_rgb(
        blend(a.r(), b.r()),
        blend(a.g(), b.g()),
        blend(a.b(), b.b()),
    )
}

fn ribbon(ui: &Ui, r: Rect, curve: impl Fn(f32) -> f32, colors: [Color32; 3]) {
    let mut mesh = Mesh::default();
    let radius = 22.0_f32.min(r.width() / 2.);
    for i in 0..=200 {
        let x = i as f32 / 200.;
        let edge = radius - r.width() * x.min(1. - x);
        let cut = if edge > 0. {
            radius - (radius * radius - edge * edge).max(0.).sqrt()
        } else {
            0.
        };
        let top = curve(x).max(cut / r.height()).min(1. - cut / r.height());
        let tail = 1. - cut / r.height();
        for j in 0..=10 {
            let f = j as f32 / 10.;
            let color = mix(mix(colors[0], colors[1], x), colors[2], f.sqrt());
            mesh.colored_vertex(
                pos2(
                    r.left() + x * r.width(),
                    r.top() + egui::lerp(top..=tail, f) * r.height(),
                ),
                color,
            );
            if i > 0 && j > 0 {
                let k = (i * 11 + j) as u32;
                mesh.add_triangle(k - 12, k - 1, k);
                mesh.add_triangle(k - 12, k, k - 11);
            }
        }
    }
    ui.painter().add(mesh);
}

pub fn wallpaper(ui: &mut Ui, time: (i32, i32), date: bool, brightness: f32) {
    let p = Palette::of(ui);
    let size = vec2(ui.available_width(), 346.);
    let (r, _) = ui.allocate_exact_size(size, Sense::hover());
    let blue = p.primary;
    let rgb = Color32::from_rgb;
    let ink = rgb(5, 15, 64);
    let deep = mix(ink, blue, 0.29);
    let sky = mix(blue, rgb(128, 238, 255), 0.54);
    let light = mix(sky, Color32::WHITE, 0.66);
    let pink = mix(blue, rgb(252, 181, 249), 0.69);
    let tone = |c| {
        mix(
            ink,
            c,
            (if p.dark { 0.70 } else { 1.0 }) * (0.25 + brightness / 115.),
        )
    };
    let layer = |f: fn(f32) -> f32, c: [Color32; 3]| ribbon(ui, r, f, c.map(tone));
    layer(|_| 0., [mix(blue, ink, 0.55), blue, sky]);
    layer(|x| 0.48 + 0.19 * (x * 4.0 - 0.92).sin(), [sky, pink, light]);
    layer(|x| 0.53 + 0.19 * (x * 4.6 - 1.42).sin(), [light, sky, blue]);
    layer(|x| 0.63 + 0.21 * (x * 4.4 - 1.1).sin(), [blue, light, deep]);
    layer(|x| 0.71 + 0.17 * (x * 4.4 + 0.25).sin(), [pink, sky, blue]);
    layer(
        |x| 0.74 + 0.17 * (x * 4.65 - 0.33).sin(),
        [light, blue, deep],
    );
    layer(|x| 0.83 + 0.13 * (x * 4. - 0.94).sin(), [sky, deep, ink]);
    let center = r.center_top();
    let white = Color32::from_gray(252);
    ui.painter().text(
        center + vec2(0., 83.),
        Align2::CENTER_CENTER,
        format!("{:02}:{:02}", time.0, time.1),
        FontId::proportional(78.),
        white,
    );
    if date {
        ui.painter().text(
            center + vec2(0., 138.),
            Align2::CENTER_CENTER,
            "8 月 16 日    星期日",
            FontId::proportional(15.),
            white,
        );
    }
    let y = r.bottom() - 17.;
    ui.painter().rect_filled(
        Rect::from_center_size(pos2(center.x, y), vec2(90., 4.)),
        2.,
        Color32::from_white_alpha(214),
    );
}
