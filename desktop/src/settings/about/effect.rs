// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from BgEffectPainter, BgEffectModifier, OS2/OS3BgFrag and
// miuix-blur/internal/Shaders.kt in the Apache-2.0 Miuix example.

use super::presets;
use egui::{Color32, Mesh, Pos2, Rect, Ui, Vec2, vec2};
use std::time::Duration;

#[derive(Default)]
pub(super) struct Clock {
    last: Option<f64>,
    visible: bool,
    phase: Phase,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Phase {
    points: f32,
    palette: f32,
}

impl Clock {
    pub fn sample(&mut self, ui: &Ui, playing: bool, visible: bool) -> Phase {
        if playing && ui.style().animation_time > 0. {
            let now = ui.input(|i| i.time);
            if let Some(last) = self.last.replace(now) {
                let delta = (now - last).max(0.) as f32;
                // At zero opacity BgEffectModifier stops moving its points.
                // BgEffectBackground's independent palette cycle continues.
                if visible && self.visible {
                    self.phase.points += delta;
                }
                self.phase.palette += delta;
            }
            self.visible = visible;
            if visible {
                ui.ctx()
                    .request_repaint_after(Duration::from_secs_f64(1. / 60.));
            }
        } else {
            self.pause();
        }
        self.phase
    }

    pub fn pause(&mut self) {
        self.last = None;
    }
}

// Colors follow 2 -> 1 -> 2 -> 3 -> 2, with a half-period pause and a
// damping 0.9, stiffness 35 spring between stages. At 0.9 s the transition
// is within 1% of its target.
fn colors(preset: &presets::Preset, time: f32) -> [[f32; 4]; 4] {
    let Some([first, third]) = preset.cycle else {
        return preset.colors;
    };
    let delay = preset.period * 0.5;
    let step = delay + 0.9;
    let cycle = [preset.colors, first, preset.colors, third];
    let i = (time / step) as usize % cycle.len();
    let t = (time % step - delay).max(0.);
    let damping = 0.9 * 35_f32.sqrt();
    let frequency = (35. - damping * damping).sqrt();
    let (sin, cos) = (frequency * t).sin_cos();
    let mix = 1. - (-damping * t).exp() * (cos + damping / frequency * sin);
    std::array::from_fn(|n| {
        std::array::from_fn(|c| {
            let from = cycle[i][n][c];
            from + mix * (cycle[(i + 1) % 4][n][c] - from)
        })
    })
}

pub(super) struct Field {
    preset: &'static presets::Preset,
    colors: [[f32; 4]; 4],
    points: [(Vec2, f32); 4],
    center: f32,
    height: f32,
    time: f32,
    dark: bool,
}

impl Field {
    pub fn new(os3: bool, wide: bool, dark: bool, full: bool, size: Vec2, phase: Phase) -> Self {
        let time = phase.points;
        let preset = presets::get(os3, wide, dark);
        let points = preset.points.map(|[x, y, r]| {
            let x = x + (time + y).sin() * preset.offset;
            (vec2(x, y + (time + x).cos() * preset.offset), r)
        });
        let height = if full { 0.8 } else { 0.5 };
        Self {
            preset,
            points,
            time,
            dark,
            colors: colors(preset, phase.palette),
            center: height / 2.,
            height: if size.x > size.y {
                size.x / size.y.max(1.)
            } else {
                height
            },
        }
    }

    fn sample(&self, uv: Vec2) -> [f32; 4] {
        let at = vec2(uv.x, 0.5 + (self.center - uv.y) / self.height);
        let noise = field_noise(vec2(uv.x, 1. - uv.y) * 1.5 - Vec2::splat(self.time));
        let mut rgb = [0_f32; 3];
        let mut alpha = 0.;
        for ((point, radius), c) in self.points.into_iter().zip(self.colors) {
            let t = smooth(1. - (at - point).length() / radius);
            for (channel, value) in rgb.iter_mut().zip(c) {
                *channel += (value * c[3] - *channel) * t;
            }
            alpha += (c[3] - alpha) * t;
        }
        // Desaturating HSV with a fixed value mixes each channel toward its peak.
        let peak = rgb[0].max(rgb[1]).max(rgb[2]);
        let [r, g, b] = rgb.map(|v| {
            (v + noise * ((peak - v) * self.preset.saturation + self.preset.light * alpha))
                .clamp(0., alpha)
        });
        [r, g, b, alpha]
    }

    pub fn paint(&self, ui: &Ui, bounds: Rect, opacity: f32, surface: Color32) {
        ui.painter().rect_filled(bounds, 0., surface);
        if opacity <= 0. || !bounds.is_positive() || !ui.is_rect_visible(bounds) {
            return;
        }
        let background = crate::gpu::about::Background {
            time: self.time,
            center: self.center,
            height: self.height,
            light: self.preset.light,
            saturation: self.preset.saturation,
            points: self
                .points
                .map(|(point, radius)| [point.x, point.y, radius, 0.]),
            colors: self.colors,
        };
        if background.paint(ui, bounds, opacity) {
            return;
        }
        // A subpixel or oversized panel does not need a dedicated GPU target.
        let mut mesh = Mesh::default();
        const NX: u32 = 32;
        const NY: u32 = 48;
        for i in 0..=NY {
            for j in 0..=NX {
                let uv = vec2(j as f32 / NX as f32, i as f32 / NY as f32);
                let [r, g, b, a] = self.sample(uv).map(|v| (255. * opacity * v).round() as u8);
                mesh.colored_vertex(
                    bounds.min + uv * bounds.size(),
                    Color32::from_rgba_premultiplied(r, g, b, a),
                );
                if i > 0 && j > 0 {
                    let n = (NX + 1) * i + j;
                    mesh.add_triangle(n - NX - 2, n - 1, n);
                    mesh.add_triangle(n - NX - 2, n, n - NX - 1);
                }
            }
        }
        ui.painter_at(bounds).add(mesh);
    }

    /// Integrate the field with three-point Gaussian quadrature on each axis.
    /// BlurEffect.kt uses 0.45 times the physical blur radius for sigma.
    pub fn ink(
        &self,
        point: Pos2,
        bounds: Rect,
        ppp: f32,
        surface: Color32,
        opacity: f32,
    ) -> Color32 {
        let uv = (point - bounds.min) / bounds.size().max(Vec2::splat(1.));
        let sigma = 100. * 0.45 / ppp;
        let d = Vec2::splat(3_f32.sqrt() * sigma) / bounds.size().max(Vec2::splat(1.));
        let mut color = [0_f32; 3];
        for x in [-1_f32, 0., 1.] {
            for y in [-1_f32, 0., 1.] {
                let weight = (4. - 3. * x.abs()) * (4. - 3. * y.abs()) / 36.;
                let sample = self.sample((uv + d * vec2(x, y)).clamp(Vec2::ZERO, Vec2::splat(1.)));
                for i in 0..3 {
                    color[i] += weight
                        * (sample[i] * opacity
                            + (1. - opacity * sample[3]) * surface[i] as f32 / 255.);
                }
            }
        }
        let ink = color.map(|base| {
            if self.dark {
                let dodge = (base / (1. - 161. / 255.)).min(1.);
                let v = base + (dodge - base) * (230. / 255.);
                v + ((v + 2. * 230. / 255. - 1.).min(1.) - v) * (77. / 255.)
            } else {
                let burn = (1. - (1. - base) / (74. / 255.)).max(0.);
                let v = base + (burn - base) * (204. / 255.);
                (v + 2. * 79. / 255. - 1.).max(0.)
            }
        });
        lab_lightness(
            ink,
            26. / 255.,
            if self.dark { 245. / 255. } else { 242. / 255. },
        )
    }
}

// Change L* while preserving a* and b* in D65 Lab. The shader's 106 mode
// maps L* to the red and green endpoints of its blend parameter.
fn lab_lightness(rgb: [f32; 3], lo: f32, hi: f32) -> Color32 {
    let [r, g, b] = rgb.map(|c| {
        if c > 0.04045 {
            ((c + 0.055) / 1.055).powf(2.4)
        } else {
            c / 12.92
        }
    });
    let xyz = [
        (0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.95047,
        0.2126 * r + 0.7152 * g + 0.0722 * b,
        (0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.08883,
    ]
    .map(|v| {
        if v > 0.008856 {
            v.cbrt()
        } else {
            7.787 * v + 16. / 116.
        }
    });
    let l = 116. * xyz[1] - 16.;
    let delta = ((hi - lo - 1.) * l + lo * 100.) / 116.;
    let [x, y, z] = xyz.map(|v| {
        let f = v + delta;
        if f.powi(3) > 0.008856 {
            f.powi(3)
        } else {
            (f - 16. / 116.) / 7.787
        }
    });
    let (x, z) = (x * 0.95047, z * 1.08883);
    let [r, g, b] = [
        3.2406 * x - 1.5372 * y - 0.4986 * z,
        -0.9689 * x + 1.8758 * y + 0.0415 * z,
        0.0557 * x - 0.204 * y + 1.057 * z,
    ]
    .map(egui::ecolor::gamma_u8_from_linear_f32);
    Color32::from_rgb(r, g, b)
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn field_noise(at: Vec2) -> f32 {
    let hash = |x: f32, y: f32| {
        let p = (x * 0.13).rem_euclid(1.);
        let q = (y * 0.13).rem_euclid(1.);
        let v = p * (q + 3.333) + q * (p + 3.333) + p * (p + 3.333);
        ((p + q + 2. * v) * (p + v)).rem_euclid(1.)
    };
    let x = at.x.floor();
    let y = at.y.floor();
    let u = smooth(at.x - x);
    let v = smooth(at.y - y);
    let row = |y| hash(x, y) * (1. - u) + hash(x + 1., y) * u;
    smooth(row(y) * (1. - v) + row(y + 1.) * v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn os2_and_os3_use_mesh_fallback_outside_local_target_limits() {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(180., 240.));
        for os3 in [false, true] {
            for (width, opacity, fallback) in [
                (0.25, 1., true),
                (200., 1., true),
                (180., 1., false),
                (180., 0., false),
            ] {
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default()
                            .frame(egui::Frame::NONE)
                            .show(ctx, |ui| {
                                let size = vec2(width, 240.);
                                let field =
                                    Field::new(os3, false, false, false, size, Phase::default());
                                field.paint(
                                    ui,
                                    Rect::from_min_size(Pos2::ZERO, size),
                                    opacity,
                                    Color32::WHITE,
                                );
                            });
                    },
                );
                let has_mesh = output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Mesh(m)
                    if m.texture_id == egui::TextureId::default() && m.is_valid() && m.vertices.len() > 4));
                let has_request = output
                    .shapes
                    .iter()
                    .any(|s| matches!(s.shape, egui::Shape::Callback(_)));
                assert_eq!(has_mesh, fallback);
                assert_eq!(has_request, !fallback && opacity > 0.);
            }
        }
    }

    #[test]
    fn palette_cycle_and_field_bounds_follow_all_background_presets() {
        for wide in [false, true] {
            for dark in [false, true] {
                let fixed = presets::get(false, wide, dark);
                assert_eq!(colors(fixed, 12.), fixed.colors);
                let os3 = presets::get(true, wide, dark);
                let [first, third] = os3.cycle.unwrap();
                let period = os3.period * 0.5 + 0.9;
                for (i, expected) in [os3.colors, first, os3.colors, third, os3.colors]
                    .into_iter()
                    .enumerate()
                {
                    assert_eq!(colors(os3, i as f32 * period + 0.2), expected);
                }
                for os3 in [false, true] {
                    let field =
                        |full, size| Field::new(os3, wide, dark, full, size, Phase::default());
                    let full = field(true, vec2(400., 800.));
                    let half = field(false, vec2(400., 800.));
                    assert_eq!((full.center, full.height), (0.4, 0.8));
                    assert_eq!((half.center, half.height), (0.25, 0.5));
                    assert_ne!(full.sample(vec2(0.5, 0.7)), half.sample(vec2(0.5, 0.7)));
                    assert_eq!(field(false, vec2(800., 400.)).height, 2.);
                }
            }
        }
    }

    #[test]
    fn clock_resumes_from_the_paused_phase() {
        let ctx = egui::Context::default();
        let mut clock = Clock::default();
        for (time, playing, visible, points, palette) in [
            (1., true, true, 0., 0.),
            (2., true, true, 1., 1.),
            (3., false, true, 1., 1.),
            (20., true, true, 1., 1.),
            (21., true, true, 2., 2.),
            (22., true, false, 2., 3.),
            (26., true, true, 2., 7.),
            (27., true, true, 3., 8.),
        ] {
            let _ = ctx.run(
                egui::RawInput {
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        assert_eq!(
                            clock.sample(ui, playing, visible),
                            Phase { points, palette }
                        );
                    });
                },
            );
        }
    }
}
