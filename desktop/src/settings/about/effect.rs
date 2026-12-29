// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from BgEffectPainter, BgEffectModifier, OS2/OS3BgFrag and
// miuix-blur/internal/Shaders.kt in the Apache-2.0 Miuix example.

use super::presets;
use egui::{Color32, Mesh, Pos2, Rect, Ui, Vec2, vec2};
use std::time::Duration;

#[derive(Default)]
pub(crate) struct Clock {
    last: Option<f64>,
    points: Option<PointAnimation>,
    os3: bool,
    phase: Phase,
}

// BgEffectModifier starts a coroutine when attached or resumed. Its first
// frame supplies the origin. Only subsequent frames can advance uAnimTime.
struct PointAnimation {
    offset: f32,
    origin: Option<i64>,
    last_emit: i64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Phase {
    points: f32,
    palette: f32,
}

impl Clock {
    pub fn sample(&mut self, ui: &Ui, playing: bool, visible: bool, os3: bool) -> Phase {
        if playing && ui.style().animation_time > 0. {
            let now = ui.input(|i| i.time);
            // The independent palette cycle keeps running at zero opacity.
            if let Some(last) = self.last.replace(now)
                && os3
                && self.os3
            {
                self.phase.palette += (now - last).max(0.) as f32;
            }
            self.os3 = os3;
            if visible {
                let tick = (now * 1e9).round() as i64;
                let points = self.points.get_or_insert(PointAnimation {
                    offset: self.phase.points,
                    origin: None,
                    last_emit: tick,
                });
                // Repeated layout passes and input-driven redraws must not
                // rebase the animation or advance it faster than 60 Hz.
                if let Some(origin) = points.origin {
                    if tick.saturating_sub(points.last_emit) >= 1_000_000_000 / 60 {
                        points.last_emit = tick;
                        self.phase.points =
                            points.offset + tick.saturating_sub(origin) as f32 / 1e9;
                    }
                } else if tick > points.last_emit {
                    points.origin = Some(tick);
                    points.last_emit = tick;
                }
                let since_emit =
                    Duration::from_nanos(tick.saturating_sub(points.last_emit).max(0) as u64);
                // egui subtracts predicted_dt from delayed requests. Preserve
                // the full frame interval for an otherwise stationary scene.
                let prediction =
                    ui.input(|i| Duration::try_from_secs_f32(i.predicted_dt).unwrap_or_default());
                ui.ctx().request_repaint_after(
                    Duration::from_secs_f64(1. / 60.)
                        .saturating_sub(since_emit)
                        .saturating_add(prediction),
                );
            } else {
                self.points = None;
            }
        } else {
            self.pause();
        }
        self.phase
    }

    pub fn pause(&mut self) {
        self.last = None;
        self.points = None;
    }
}

// BgEffectBackground remembers the interpolated stage across effect changes.
// Relaunching the animation waits half a period before moving to floor(stage)+1.
#[derive(Default)]
pub(super) struct PaletteCycle {
    active: Option<(bool, bool)>,
    started: f32,
    from: f32,
    stage: f32,
}

impl PaletteCycle {
    pub(super) fn pause(&mut self) {
        self.active = None;
    }

    pub(super) fn sample(
        &mut self,
        phase: Phase,
        playing: bool,
        preset: &presets::Preset,
        layout_and_theme: (bool, bool),
    ) -> [[f32; 4]; 4] {
        if !playing || preset.cycle.is_none() {
            self.pause();
        } else {
            if self.active != Some(layout_and_theme) {
                self.active = Some(layout_and_theme);
                self.started = phase.palette;
                self.from = self.stage;
            }
            self.stage = color_stage(self.from, phase.palette - self.started, preset.period);
        }
        colors_at_stage(preset, self.stage)
    }
}

// Damping 0.9, stiffness 35. At 0.9 s the spring is within 1% of its target.
// Only the first spring after a restart can begin at a fractional stage.
fn color_stage(from: f32, elapsed: f32, period: f32) -> f32 {
    let delay = period * 0.5;
    let step = delay + 0.9;
    let completed = (elapsed / step).floor();
    let start = if completed == 0. {
        from
    } else {
        (from.floor() + completed) % 4.
    };
    let t = elapsed - completed * step - delay;
    if t <= 0. {
        return start;
    }
    let damping = 0.9 * 35_f32.sqrt();
    let frequency = (35. - damping * damping).sqrt();
    let (sin, cos) = (frequency * t).sin_cos();
    let mix = 1. - (-damping * t).exp() * (cos + damping / frequency * sin);
    start + (start.floor() + 1. - start) * mix
}

fn colors(preset: &presets::Preset, time: f32) -> [[f32; 4]; 4] {
    if preset.cycle.is_none() {
        return preset.colors;
    }
    colors_at_stage(preset, color_stage(0., time, preset.period))
}

// BgEffectPainter maps stage indices to color sets 2 -> 1 -> 2 -> 3 -> 2.
fn colors_at_stage(preset: &presets::Preset, stage: f32) -> [[f32; 4]; 4] {
    let Some([first, third]) = &preset.cycle else {
        return preset.colors;
    };
    let cycle = [&preset.colors, first, &preset.colors, third];
    let i = stage as usize % cycle.len();
    let mix = stage.fract();
    if mix == 0. {
        return *cycle[i];
    }
    std::array::from_fn(|n| {
        std::array::from_fn(|c| {
            let from = cycle[i][n][c];
            from + mix * (cycle[(i + 1) % 4][n][c] - from)
        })
    })
}

pub(crate) struct Field {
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
        let preset = presets::get(os3, wide, dark);
        Self::with_colors(
            preset,
            dark,
            full,
            size,
            phase,
            colors(preset, phase.palette),
        )
    }

    pub(super) fn with_colors(
        preset: &'static presets::Preset,
        dark: bool,
        full: bool,
        size: Vec2,
        phase: Phase,
        colors: [[f32; 4]; 4],
    ) -> Self {
        let time = phase.points;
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
            colors,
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
        self.paint_field(ui, bounds, opacity, surface, None);
    }

    /// ForegroundBlurDemo captures the same animated field inside a Card.
    /// Clip both the base fill and field before the text mask is submitted.
    pub(crate) fn paint_card(&self, ui: &Ui, bounds: Rect, surface: Color32) {
        let path = miuix::geometry::squircle_points(bounds, 16.);
        if path.len() < 3 {
            return;
        }
        self.paint_field(ui, bounds, 1., surface, Some(&path));
    }

    fn paint_field(
        &self,
        ui: &Ui,
        bounds: Rect,
        opacity: f32,
        surface: Color32,
        path: Option<&[Pos2]>,
    ) {
        if !bounds.is_positive() || !ui.is_rect_visible(bounds) {
            return;
        }
        let fill = || {
            if let Some(path) = path {
                ui.painter().add(egui::Shape::convex_polygon(
                    path.to_vec(),
                    surface,
                    egui::Stroke::NONE,
                ));
            } else {
                ui.painter().rect_filled(bounds, 0., surface);
            }
        };
        // For an opaque surface, fade the composited texture toward the
        // same surface. Scrolling then changes only the mesh tint, keeping
        // a paused texture reusable. Translucent themes need separate layers.
        let composite = surface.a() == 255;
        let needs_fill = !composite || opacity < 1.;
        if needs_fill {
            fill();
        }
        if opacity <= 0. {
            return;
        }
        let background = crate::gpu::about::Background {
            surface: if composite {
                surface
            } else {
                Color32::TRANSPARENT
            },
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
        if background.paint(ui, bounds, opacity, path) {
            return;
        }
        // A subpixel or oversized panel does not need a dedicated GPU target.
        if !needs_fill {
            fill();
        }
        let mut mesh = Mesh::default();
        const NX: u32 = 32;
        const NY: u32 = 48;
        for i in 0..=NY {
            let v = i as f32 / NY as f32;
            // Restrict each row to the symmetric card contour. Keep sampling
            // the original UVs so the corners cannot stretch the field.
            let y = egui::lerp(bounds.top()..=bounds.bottom(), v);
            let inset = path.map_or(0., |path| {
                let mut left = bounds.center().x;
                for (&a, &b) in path.iter().zip(path.iter().cycle().skip(1)) {
                    if a.y != b.y && (a.y.min(b.y)..=a.y.max(b.y)).contains(&y) {
                        left = left.min(a.x + (b.x - a.x) * ((y - a.y) / (b.y - a.y)));
                    }
                }
                ((left - bounds.left()) / bounds.width()).clamp(0., 0.5)
            });
            for j in 0..=NX {
                let uv = vec2(egui::lerp(inset..=1. - inset, j as f32 / NX as f32), v);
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
        // BackdropEffects converts its 100 dp radius to pixels before blur.
        // Here the field is in logical points, so only the clamp to the
        // first/last texel centers depends on pixel density.
        let size = bounds.size().max(Vec2::splat(1.));
        let uv = (point - bounds.min) / size;
        let inset = (Vec2::splat(0.5 / ppp) / size).min(Vec2::splat(0.5));
        let sigma = 100. * 0.45;
        let d = Vec2::splat(3_f32.sqrt() * sigma) / size;
        let mut color = [0_f32; 3];
        for x in [-1_f32, 0., 1.] {
            for y in [-1_f32, 0., 1.] {
                let weight = (4. - 3. * x.abs()) * (4. - 3. * y.abs()) / 36.;
                let sample =
                    self.sample((uv + d * vec2(x, y)).clamp(inset, Vec2::splat(1.) - inset));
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
    fn foreground_fallback_clips_the_field_to_the_card_corners() {
        let ctx = egui::Context::default();
        let card = Rect::from_min_size(Pos2::ZERO, vec2(360., 280.));
        // A card taller than the viewport must take the CPU path.
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(360., 200.))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        let field =
                            Field::new(true, false, false, true, card.size(), Phase::default());
                        field.paint_card(ui, card, Color32::WHITE);
                    });
            },
        );
        let mesh = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Mesh(m) if m.texture_id == egui::TextureId::default() => Some(m),
                _ => None,
            })
            .unwrap();
        assert!(mesh.is_valid());
        assert_eq!(mesh.calc_bounds(), card);
        for v in &mesh.vertices {
            if v.pos.y == card.top() || v.pos.y == card.bottom() {
                assert!(v.pos.x > card.left() && v.pos.x < card.right());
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
    fn restarting_the_about_effect_holds_its_interpolated_colors_for_half_a_period() {
        let phone = presets::get(true, false, false);
        let delay = f64::from(phone.period) * 0.5;
        for switch_to_os2 in [false, true] {
            let ctx = egui::Context::default();
            let mut clock = Clock::default();
            let mut cycle = PaletteCycle::default();
            let mut sample = |time, playing, os3| {
                let mut result = None;
                let _ = ctx.run(
                    egui::RawInput {
                        time: Some(time),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            let phase = clock.sample(ui, playing, true, os3);
                            let preset = presets::get(os3, false, false);
                            result = Some(cycle.sample(phase, playing, preset, (false, false)));
                        });
                    },
                );
                result.unwrap()
            };
            assert_eq!(sample(0., true, true), phone.colors);
            let mid = delay + 0.5;
            let held = sample(mid, true, true);
            assert_eq!(held, colors(phone, mid as f32));
            assert_ne!(held, phone.colors);
            let stopped = sample(mid + 0.5, switch_to_os2, !switch_to_os2);
            if switch_to_os2 {
                assert_eq!(stopped, presets::get(false, false, false).colors);
            } else {
                assert_eq!(stopped, held);
            }

            let resume = mid + 10.;
            assert_eq!(sample(resume, true, true), held);
            assert_eq!(sample(resume + delay, true, true), held);
            let next = phone.cycle.unwrap()[0];
            let moving = sample(resume + delay + 0.25, true, true);
            assert_ne!(moving, held);
            assert_ne!(moving, next);
            assert_eq!(sample(resume + delay + 1., true, true), next);
        }
    }

    #[test]
    fn changing_theme_or_layout_keeps_the_stage_and_starts_a_new_delay() {
        let mut cycle = PaletteCycle::default();
        let mut sample = |palette, wide, dark| {
            let phase = Phase {
                palette,
                ..Phase::default()
            };
            let preset = presets::get(true, wide, dark);
            cycle.sample(phase, true, preset, (wide, dark))
        };
        let phone = presets::get(true, false, false);
        let dark = presets::get(true, false, true);
        let wide = presets::get(true, true, true);
        let t = phone.period * 0.5 + 0.5;
        sample(0., false, false);
        sample(t, false, false);
        let stage = color_stage(0., t, phone.period);
        assert!(stage > 0. && stage < 1.);
        assert_eq!(sample(t, false, true), colors_at_stage(dark, stage));
        let switch = t + dark.period * 0.5;
        assert_eq!(sample(switch, false, true), colors_at_stage(dark, stage));
        assert_eq!(sample(switch, true, true), colors_at_stage(wide, stage));
        assert_eq!(
            sample(switch + wide.period * 0.5, true, true),
            colors_at_stage(wide, stage)
        );
    }

    #[test]
    fn foreground_keeps_os3_palette_while_os2_points_move() {
        let ctx = egui::Context::default();
        let mut clock = Clock::default();
        for (time, os3, palette) in [
            (0., true, 0.),
            (0.5, true, 0.5),
            (3., true, 3.),
            (4., false, 3.),
            (9., false, 3.),
            (10., true, 3.),
            (11., true, 4.),
        ] {
            let _ = ctx.run(
                egui::RawInput {
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let phase = clock.sample(ui, true, true, os3);
                        assert_eq!(
                            phase,
                            Phase {
                                points: (time as f32 - 0.5).max(0.),
                                palette
                            }
                        );
                    });
                },
            );
        }
    }

    #[test]
    fn foreground_ink_keeps_the_same_logical_radius_across_densities() {
        let card = Rect::from_min_size(Pos2::ZERO, vec2(360., 280.));
        for os3 in [false, true] {
            for dark in [false, true] {
                let field = Field::new(os3, false, dark, true, card.size(), Phase::default());
                let surface = miuix::Colors::fixed(dark).surface;
                // All nine Gaussian samples lie inside the field.
                for x in [90., 180., 270.] {
                    let point = egui::pos2(x, 140.);
                    assert_eq!(
                        field.ink(point, card, 1., surface, 1.),
                        field.ink(point, card, 1.75, surface, 1.)
                    );
                }
            }
        }
    }

    #[test]
    fn background_deadline_preserves_input_and_sleeps_when_out_of_view() {
        for predicted_dt in [1. / 30., 1. / 60., 1. / 144.] {
            let ctx = egui::Context::default();
            let mut clock = Clock::default();
            let mut delay = |visible, input| {
                let output = ctx.run(
                    egui::RawInput {
                        predicted_dt,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            clock.sample(ui, true, visible, true);
                            if input {
                                ctx.request_repaint();
                            }
                        });
                    },
                );
                output.viewport_output[&egui::ViewportId::ROOT].repaint_delay
            };
            for _ in 0..4 {
                delay(true, false);
            }
            assert_eq!(delay(true, false), Duration::from_secs_f64(1. / 60.));
            assert_eq!(delay(false, false), Duration::MAX);
            assert_eq!(delay(true, true), Duration::ZERO);
        }
    }

    #[test]
    fn shader_time_uses_the_first_frame_as_origin_and_skips_early_redraws() {
        let ctx = egui::Context::default();
        let mut clock = Clock::default();
        let mut sample = |nanos: i64| {
            let mut points = None;
            let _ = ctx.run(
                egui::RawInput {
                    time: Some(nanos as f64 / 1e9),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let first = clock.sample(ui, true, true, true);
                        assert_eq!(first, clock.sample(ui, true, true, true));
                        points = Some(first.points);
                    });
                },
            );
            points.unwrap()
        };
        // Integer nanoseconds, following withFrameNanos at 60 Hz.
        let frame = |n: i64| (n * 1_000_000_000 + 30) / 60;
        assert_eq!(sample(0), 0.);
        assert_eq!(sample(frame(1)), 0.);
        assert_eq!(sample(frame(2) - 1), 0.);
        let first = sample(frame(2));
        assert_eq!(first, 16_666_666_f32 / 1e9);
        assert_eq!(sample(frame(2) + 8_000_000), first);
        for n in 3..=60 {
            assert_eq!(sample(frame(n)), (frame(n) - frame(1)) as f32 / 1e9);
        }
    }

    #[test]
    fn clock_resumes_from_the_paused_phase() {
        let ctx = egui::Context::default();
        let mut clock = Clock::default();
        for (time, playing, visible, points, palette) in [
            (1., true, true, 0., 0.),
            (1.5, true, true, 0., 0.5),
            (2., true, true, 0.5, 1.),
            (3., false, true, 0.5, 1.),
            (20., true, true, 0.5, 1.),
            (20.5, true, true, 0.5, 1.5),
            (21., true, true, 1., 2.),
            (22., true, false, 1., 3.),
            (26., true, true, 1., 7.),
            (26.5, true, true, 1., 7.5),
            (27., true, true, 1.5, 8.),
        ] {
            let _ = ctx.run(
                egui::RawInput {
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        assert_eq!(
                            clock.sample(ui, playing, visible, true),
                            Phase { points, palette }
                        );
                    });
                },
            );
        }
    }
}
