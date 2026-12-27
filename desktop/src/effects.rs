// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Native equivalents of the example BlurSection.kt controls.
use egui::{
    Align2, Color32, Context, FontId, Id, Rect, Sense, TextureHandle, TextureId, Ui, pos2, vec2,
};
use miuix::{
    Card, GlassSurface, SliderPreference, SmallTitle, SpinnerPreference, SwitchPreference,
    geometry::squircle_points,
};

#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub radius: f32,
    pub direction: usize,
    pub start: f32,
    pub end: f32,
    pub curve: f32,
    pub noise: f32,
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            radius: 20.,
            direction: 1,
            start: 0.,
            end: 1.,
            curve: 1.,
            noise: 0.,
            brightness: 0.,
            contrast: 1.,
            saturation: 1.,
        }
    }
}
impl Config {
    pub fn get(ctx: &Context) -> Self {
        ctx.data(|d| {
            d.get_temp::<Self>(Id::new("blur-configuration"))
                .unwrap_or_default()
        })
    }
    fn apply(self, ctx: &Context) {
        ctx.data_mut(|d| d.insert_temp(Id::new("blur-configuration"), self));
    }
}
pub struct Effects {
    settings: [Config; 3],
    wallpaper: Option<TextureHandle>,
    blend: [usize; 3],
    stroke: usize,
    dynamic: bool,
}
impl Default for Effects {
    fn default() -> Self {
        Self {
            settings: [
                Config {
                    radius: 40.,
                    ..Default::default()
                },
                Config {
                    direction: 0,
                    ..Default::default()
                },
                Config {
                    radius: 5.,
                    ..Default::default()
                },
            ],
            wallpaper: None,
            blend: [0, 0, 1],
            stroke: 1,
            dynamic: true,
        }
    }
}
fn wallpaper(ctx: &Context) -> TextureHandle {
    let mut decoder = image_webp::WebPDecoder::new(std::io::Cursor::new(include_bytes!(
        "../assets/blur_test.webp"
    )))
    .expect("bundled blur example");
    let (w, h) = decoder.dimensions();
    let mut data = vec![0; decoder.output_buffer_size().expect("wallpaper dimensions")];
    decoder
        .read_image(&mut data)
        .expect("bundled WebP is complete");
    let size = [w as usize, h as usize];
    let pixels = if decoder.has_alpha() {
        egui::ColorImage::from_rgba_unmultiplied(size, &data)
    } else {
        egui::ColorImage::from_rgb(size, &data)
    };
    ctx.load_texture("blur_test", pixels, egui::TextureOptions::LINEAR)
}
impl Effects {
    pub fn background(&mut self, ui: &Ui, rect: Rect) {
        let tex = self.wallpaper.get_or_insert_with(|| wallpaper(ui.ctx()));
        let native = tex.size_vec2();
        let cover = (rect.size() / native).max_elem();
        let uv = Rect::from_center_size(pos2(0.5, 0.5), rect.size() / native / cover);
        let mut path = egui::epaint::tessellator::Path::default();
        path.add_line_loop(&squircle_points(rect, 16.));
        let mut mesh = egui::Mesh::with_texture(tex.id());
        path.fill_with_uv(
            1. / ui.pixels_per_point(),
            Color32::WHITE,
            tex.id(),
            |pt| uv.min + (pt - rect.min) / rect.size() * uv.size(),
            &mut mesh,
        );
        ui.painter().add(mesh);
    }

    pub fn show(&mut self, ui: &mut Ui, route: &str) {
        const DIRECTIONS: [&str; 4] = ["Top", "Bottom", "Left", "Right"];
        const BLENDS: [&str; 5] = [
            "None",
            "Info Thin",
            "Info Regular",
            "Colored Thin",
            "Colored Regular",
        ];
        const EDGES: [&str; 4] = ["None", "Small", "Middle", "Large"];
        let i = match route {
            "Progressive Blur" => 1,
            "Foreground Blur" => 2,
            _ => 0,
        };
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 280.), Sense::hover());
        let center = rect.center();
        if i != 2 {
            self.background(ui, rect);
        } else {
            let painter = ui.painter_at(rect);
            miuix::geometry::fill_squircle(&painter, rect, 16., Color32::from_rgb(62, 88, 166));
            let t = if self.dynamic {
                ui.ctx().request_repaint();
                ui.input(|i| i.time as f32) * 0.4
            } else {
                0.
            };
            for (phase, color) in [(0., 0x579cf7), (2., 0xaf84e9), (4., 0x2fbeb1)] {
                let a = t + phase;
                painter.circle_filled(
                    center + vec2(88. * a.sin(), 50. * a.cos()),
                    84.,
                    Color32::from_rgb((color >> 16) as u8, (color >> 8) as u8, color as u8),
                );
            }
            painter.text(
                center,
                Align2::CENTER_CENTER,
                "Foreground Blur\nMiuix Demo",
                FontId::proportional(32.),
                Color32::WHITE,
            );
        }
        let config = &mut self.settings[i];
        let area = if i == 0 {
            Rect::from_center_size(center, vec2(rect.width() * 0.8, 140.))
        } else {
            rect
        };
        let radius = if i == 0 { 24. } else { 16. };
        let surface = GlassSurface::new()
            .corner_radius(radius)
            .shadow(false)
            .stroke(i == 0 && self.stroke != 0)
            .backdrop_texture(TextureId::User(u64::MAX - 2 - i as u64));
        surface.paint(ui, area);
        let dark = ui.visuals().dark_mode;
        let blend = self.blend[i];
        if blend > 0 {
            let alpha = if blend % 2 == 1 { 36 } else { 74 };
            let color = if blend >= 3 {
                miuix::Palette::of(ui)
                    .primary
                    .gamma_multiply(alpha as f32 / 255.)
            } else if dark {
                Color32::from_black_alpha(alpha)
            } else {
                Color32::from_white_alpha(alpha)
            };
            miuix::geometry::fill_squircle(ui.painter(), area, radius, color);
        }
        if i < 2 {
            let text = if i == 1 {
                format!(
                    "Progressive Blur\n{} | R={} | {}",
                    DIRECTIONS[config.direction], config.radius as i32, BLENDS[blend]
                )
            } else {
                format!(
                    "Texture Blur | R={}\n{} | {}",
                    config.radius as i32, BLENDS[blend], EDGES[self.stroke]
                )
            };
            let galley = ui.painter().layout_job(egui::text::LayoutJob::simple(
                text,
                FontId::proportional(16.),
                Color32::WHITE,
                area.width() - 12.,
            ));
            ui.painter().galley(
                center - galley.rect.center().to_vec2(),
                galley,
                Color32::WHITE,
            );
        }
        ui.add_space(12.);
        ui.add(SmallTitle::new("Settings").inset(16.));
        Card::new().show(ui, |ui| {
            if i == 1 {
                SpinnerPreference::new("Direction", &mut config.direction, &DIRECTIONS).show(ui);
            }
            SpinnerPreference::new("Blend Mode", &mut self.blend[i], &BLENDS).show(ui);
            if i == 0 {
                SpinnerPreference::new("Edge Stroke", &mut self.stroke, &EDGES).show(ui);
            }
            if i == 2 {
                ui.add(SwitchPreference::new(
                    "Dynamic Background",
                    &mut self.dynamic,
                ));
            }
            ui.add(miuix::Divider);
            let mut slider = |name: &str, value: &mut f32, lo, hi| {
                let label = format!("{value:.2}");
                ui.add(SliderPreference::new(name, value, lo..=hi).value_text(&label));
            };
            slider(
                "Blur Radius",
                &mut config.radius,
                0.,
                if i == 1 { 50. } else { 100. },
            );
            slider("Noise", &mut config.noise, 0., 0.1);
            if i == 1 {
                slider("Start", &mut config.start, 0., 1.);
                slider("End", &mut config.end, 0., 1.);
                slider("Curve", &mut config.curve, 0.25, 3.);
            } else {
                slider("Brightness", &mut config.brightness, -1., 1.);
                slider("Contrast", &mut config.contrast, 0., 3.);
                slider("Saturation", &mut config.saturation, 0., 3.);
            }
        });
        config.apply(ui.ctx());
    }
}
