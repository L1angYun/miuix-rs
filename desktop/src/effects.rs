// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Native equivalents of the example BlurSection.kt controls.
use egui::{Color32, Context, Id, Rect, Sense, TextureHandle, TextureId, Ui, pos2, vec2};
use miuix::{
    Card, EdgeLightSource, EdgePeak, EdgeStroke, GlassEffect, GlassShape, SliderPreference,
    SmallTitle, SpinnerPreference, SwitchPreference, geometry::squircle_points,
    typography::TextStyles,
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
}

// ColorBlendToken.kt order for the two backdrop examples. The foreground
// example has its own subset, plus Logo Blend and Info Colored.
const BLENDS: [&str; 12] = [
    "None",
    "Info Thin",
    "Info Regular",
    "Colored Thin",
    "Colored Regular",
    "Colored Thick",
    "Pured Regular",
    "Pured Thick",
    "Overlay Thin",
    "Overlay Thick",
    "Logo Blend",
    "Info Colored",
];
const FOREGROUND_BLENDS: [usize; 8] = [0, 10, 3, 4, 5, 6, 8, 11];

/// A draw-list marker scopes settings to this preview, even while two pages
/// are visible during a route transition. Foreground text follows the marker.
#[derive(Clone, Copy)]
pub(crate) struct Preview {
    pub config: Config,
    pub blend: usize,
    pub dark: bool,
    pub texture: TextureId,
}

impl Preview {
    pub(crate) fn begin(self, painter: &egui::Painter, rect: Rect) {
        painter.add(egui::Shape::Callback(egui::PaintCallback {
            rect,
            callback: std::sync::Arc::new(self),
        }));
    }
}

// EdgeStrokes (bloom), distinct from the glass surface's GlassEdgeStrokes.
fn edge(index: usize, dark: bool) -> Option<EdgeStroke> {
    let (bevel, alpha, primary, y, z, secondary) = match (index, dark) {
        (1, false) => (3.5, 13, 0.3, 0.6, -0.5, 0.2),
        (1, true) => (1.7, 13, 0.4, 0.6, -0.5, 0.25),
        (2, false) => (2.8, 13, 0.4, 0.8, -0.5, 0.25),
        (2, true) => (2., 15, 0.5, 0.8, -0.5, 0.25),
        (3, false) => (2.6, 13, 0.6, 0.95, -0.5, 0.35),
        (3, true) => (2.3, 20, 0.6, 0.95, -0.36, 0.25),
        _ => return None,
    };
    Some(EdgeStroke {
        width: 0.8,
        bevel,
        color: Color32::from_white_alpha(alpha),
        primary: EdgeLightSource::new(0.5, 0.5, -0.5, primary),
        secondary: EdgeLightSource::new(0.5, y, z, secondary),
        peak: EdgePeak::Axial,
    })
}
pub struct Effects {
    settings: [Config; 3],
    wallpaper: Option<TextureHandle>,
    blend: [usize; 3],
    stroke: usize,
    dynamic: bool,
    phase: f32,
}
impl Default for Effects {
    fn default() -> Self {
        Self {
            settings: [
                Config {
                    radius: 40.,
                    noise: 0.0045,
                    ..Default::default()
                },
                Config {
                    direction: 0,
                    ..Default::default()
                },
                Config {
                    radius: 100.,
                    noise: 0.0045,
                    ..Default::default()
                },
            ],
            wallpaper: None,
            blend: [5, 0, 1],
            stroke: 3,
            dynamic: true,
            phase: 0.,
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
        const EDGES: [&str; 4] = [
            "Disabled",
            "Large Container",
            "Medium Container",
            "Small Container",
        ];
        let i = match route {
            "Progressive Blur" => 1,
            "Foreground Blur" => 2,
            _ => 0,
        };
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 280.), Sense::hover());
        let center = rect.center();
        let styles = TextStyles::default();
        if i != 2 {
            self.background(ui, rect);
        } else {
            let painter = ui.painter_at(rect);
            miuix::geometry::fill_squircle(&painter, rect, 16., Color32::from_rgb(62, 88, 166));
            if self.dynamic && ui.style().animation_time > 0. && ui.is_rect_visible(rect) {
                self.phase += 0.4 * ui.input(|i| i.stable_dt.min(0.1));
                ui.ctx().request_repaint();
            }
            for (phase, color) in [(0., 0x579cf7), (2., 0xaf84e9), (4., 0x2fbeb1)] {
                let a = self.phase + phase;
                painter.circle_filled(
                    center + vec2(88. * a.sin(), 50. * a.cos()),
                    84.,
                    Color32::from_rgb((color >> 16) as u8, (color >> 8) as u8, color as u8),
                );
            }
        }
        let config = &mut self.settings[i];
        let mut area = if i == 0 {
            Rect::from_center_size(center, vec2(rect.width() * 0.8, 140.))
        } else {
            rect
        };
        let dark = ui.visuals().dark_mode;
        let blend = if i == 2 {
            FOREGROUND_BLENDS[self.blend[i]]
        } else {
            self.blend[i]
        };
        let texture = TextureId::User(u64::MAX - 2 - i as u64);
        let mask = (i == 2 && ui.is_rect_visible(area)).then(|| {
            // Compose's DstIn uses the glyphs only as coverage. The
            // background, without text, is the input to the Gaussian.
            let mut job = styles.title1.bold().layout_job(
                ui,
                "Foreground Blur\nMiuix Demo",
                Color32::WHITE,
                rect.width(),
            );
            job.halign = egui::Align::Center;
            let galley = ui.painter().layout_job(job);
            let pos = center - galley.rect.center().to_vec2();
            area = galley
                .rect
                .translate(pos.to_vec2())
                .expand(2.)
                .intersect(rect);
            (pos, galley)
        });
        // A scrolled-out text mask must not leave a marker that can claim
        // the next page's foreground during a transition.
        if ui.is_rect_visible(area) {
            Preview {
                config: *config,
                blend,
                dark,
                texture,
            }
            .begin(ui.painter(), rect);
            if let Some((pos, galley)) = mask {
                ui.painter_at(rect).galley(pos, galley, Color32::WHITE);
            }
            let mut effect = GlassEffect::new().shading(false).backdrop_texture(texture);
            if i == 0 {
                effect = effect.stroke(edge(self.stroke, dark));
            }
            effect
                .shape(
                    [
                        GlassShape::new(24.),
                        GlassShape::new(16.),
                        GlassShape::RECTANGLE,
                    ][i],
                )
                .paint(ui, area);
        }
        if i < 2 && ui.is_rect_visible(area) {
            let width = (area.width() - 12.).max(1.);
            let layout = |style: miuix::typography::TextStyle, text: &str, color| {
                let mut job = style.layout_job(ui, text, color, width);
                job.halign = egui::Align::Center;
                ui.painter().layout_job(job)
            };
            let draw = |g: std::sync::Arc<egui::Galley>, offset| {
                ui.painter_at(area).galley(
                    center - g.rect.center().to_vec2() + vec2(0., offset),
                    g,
                    Color32::WHITE,
                );
            };
            if i == 1 {
                let label = format!(
                    "Progressive Blur\n{} | R={} | {}",
                    DIRECTIONS[config.direction], config.radius as i32, BLENDS[blend]
                );
                draw(layout(styles.headline2, &label, Color32::WHITE), 0.);
            } else {
                let colors = miuix::Colors::of(ui);
                let title = format!("Texture Blur | R={}", config.radius as i32);
                let caption = format!("{} | {}", BLENDS[blend], EDGES[self.stroke]);
                let title = layout(styles.headline2, &title, colors.on_background);
                let caption = layout(styles.body2, &caption, colors.on_surface_variant_actions);
                let y = title.size().y * 0.5 + 2.;
                draw(title, -caption.size().y * 0.5 - 2.);
                draw(caption, y);
            }
        }
        ui.add_space(12.);
        ui.add(SmallTitle::new("Settings").inset(16.));
        Card::new().show(ui, |ui| {
            if i == 1 {
                SpinnerPreference::new("Direction", &mut config.direction, &DIRECTIONS).show(ui);
            }
            let foreground = FOREGROUND_BLENDS.map(|i| BLENDS[i]);
            let modes = if i == 2 {
                &foreground[..]
            } else {
                &BLENDS[..10]
            };
            SpinnerPreference::new("Blend Mode", &mut self.blend[i], modes).show(ui);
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
                let label = match name {
                    "Blur Radius" => format!("{}", *value as i32),
                    "Noise" => format!("{value:.4}"),
                    _ => format!("{value:.2}"),
                };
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_preview_carries_its_own_defaults_and_a_clipped_mask_leaves_no_marker() {
        let ctx = Context::default();
        let mut effects = Effects::default();
        let mut render = |route, height| {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(360., height))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| effects.show(ui, route));
                },
            );
            ctx.tessellate(output.shapes, output.pixels_per_point)
                .into_iter()
                .find_map(|job| match job.primitive {
                    egui::epaint::Primitive::Callback(cb) => {
                        cb.callback.downcast_ref::<Preview>().copied()
                    }
                    _ => None,
                })
        };
        for (route, blend, radius, noise) in [
            ("Texture Blur", "Colored Thick", 40., 0.0045),
            ("Progressive Blur", "None", 20., 0.),
            ("Foreground Blur", "Logo Blend", 100., 0.0045),
        ] {
            let preview = render(route, 320.).unwrap();
            assert_eq!(BLENDS[preview.blend], blend);
            assert_eq!(
                (preview.config.radius, preview.config.noise),
                (radius, noise)
            );
            assert_eq!(Config::get(&ctx).radius, Config::default().radius);
        }
        assert!(render("Foreground Blur", 40.).is_none());
    }
}
