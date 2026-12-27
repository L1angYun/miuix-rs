// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//
// Rust adaptation of the Apache-2.0 Miuix GlassNavigationBar, GlassMotion,
// GlassNavigationIndicator, NavigationDragTarget and GlassShader.kt.

//! Floating navigation using Miuix's glass capsule and independent edge springs.
//! The host can supply a full-screen glass texture or a uniform, pre-blurred
//! backdrop. Without either, the bar uses the theme surface container.

use crate::{
    Badge, Palette,
    geometry::{DEFAULT_EXTENSION, fill_squircle, squircle_points, squircle_points_with_extension},
};
use egui::{
    Align, Align2, Color32, FontId, Key, Mesh, Painter, Rect, Response, Sense, Shape, Stroke,
    TextureId, Ui, Vec2, Widget, WidgetInfo, WidgetType, pos2, vec2,
};
use std::f32::consts::TAU;

const INSET: f32 = 8.;
const OVERHANG: f32 = 5.;
const EDGE: f32 = INSET - OVERHANG;
const ICON: f32 = 25.;
const HEIGHT: f32 = 54.;
const LEAD: (f32, f32) = (0.7, 0.4);
const TRAIL: (f32, f32) = (0.75, 0.5);
const FOLLOW: (f32, f32) = (1., 0.15);

type IconPainter<'a> = dyn Fn(&Painter, usize, Rect, Color32, bool) + 'a;

/// Badge changes never replace a destination's drag or selection state.
#[derive(Default)]
pub(crate) struct Badges<'a>(Vec<Option<Badge<'a>>>);

impl<'a> Badges<'a> {
    pub(crate) fn set(&mut self, index: usize, count: usize, badge: Badge<'a>) {
        if index < count {
            if index >= self.0.len() {
                self.0.resize(index + 1, None);
            }
            self.0[index] = Some(badge);
        }
    }

    pub(crate) fn get(&self, index: usize) -> Option<Badge<'a>> {
        self.0.get(index).copied().flatten()
    }

    pub(crate) fn overlap(width: f32) -> Vec2 {
        if width > 6. {
            vec2(12., 14.)
        } else {
            Vec2::splat(6.)
        }
    }
}

/// Equal-width destinations with an animated indicator. Dragging previews the
/// hovered destination and commits only on release. Empty captions omit text.
#[must_use = "Add this widget to a Ui with ui.add(...)"]
pub struct GlassNavigationBar<'a> {
    selected: &'a mut usize,
    labels: &'a [&'a str],
    icons: &'a [&'a str],
    paint_icon: Option<Box<IconPainter<'a>>>,
    badges: Badges<'a>,
    margin: f32,
    gap: f32,
    limit: f32,
    backdrop: Option<Color32>,
    backdrop_texture: Option<TextureId>,
    radius: Option<f32>,
    extension: f32,
    surface_alpha: f32,
    stroke_width: f32,
    dynamic: bool,
    font_scale: f32,
}

impl<'a> GlassNavigationBar<'a> {
    /// The example app uses 24 points on either side and 21 below.
    pub fn new(selected: &'a mut usize, labels: &'a [&'a str]) -> Self {
        Self {
            selected,
            labels,
            icons: &[],
            paint_icon: None,
            badges: Badges::default(),
            margin: 24.,
            gap: 21.,
            limit: f32::INFINITY,
            backdrop: None,
            backdrop_texture: None,
            radius: None,
            extension: DEFAULT_EXTENSION,
            surface_alpha: 1.0,
            stroke_width: 0.8,
            dynamic: false,
            font_scale: 1.,
        }
    }

    pub fn icons(mut self, icons: &'a [&'a str]) -> Self {
        self.icons = icons;
        self
    }

    /// Overlay a dot or short count on an icon without widening its slot.
    pub fn badge(mut self, index: usize, badge: Badge<'a>) -> Self {
        self.badges.set(index, self.labels.len(), badge);
        self
    }

    /// Paint a 25-point vector icon using the supplied animated color.
    pub fn icon_painter(
        mut self,
        paint: impl Fn(&Painter, usize, Rect, Color32, bool) + 'a,
    ) -> Self {
        self.paint_icon = Some(Box::new(paint));
        self
    }

    pub fn horizontal_margin(mut self, points: f32) -> Self {
        self.margin = points.max(0.);
        self
    }

    pub fn default_window_insets_padding(mut self, enabled: bool) -> Self {
        self.gap = if enabled { 21. } else { 0. };
        self
    }

    pub fn capsule_max_width(mut self, width: f32) -> Self {
        self.limit = width.max(0.);
        self
    }

    /// Optional width limit from GlassNavigationBarDefaults.maxWidth.
    pub fn max_width(count: usize) -> f32 {
        (2. * INSET + 82. * count as f32).min(344.)
    }

    /// Color of the backdrop after a 20-point blur. For a flat background
    /// supply its color directly. No framebuffer readback is performed.
    pub fn backdrop(mut self, color: Color32) -> Self {
        self.backdrop = Some(color);
        self
    }

    /// Sample a full-screen texture containing the blurred, color-treated
    /// backdrop. The host supplies the texture before rendering egui's meshes.
    /// Takes precedence over [`Self::backdrop`].
    pub fn backdrop_texture(mut self, texture: TextureId) -> Self {
        self.backdrop_texture = Some(texture);
        self
    }

    /// Override the capsule's default radius of half its measured height.
    pub fn corner_radius(mut self, radius: f32) -> Self {
        self.radius = Some(radius.max(0.0));
        self
    }

    /// Continuous corner span, from circular (1) to the maximum extension (2).
    pub fn corner_extension(mut self, extension: f32) -> Self {
        if extension.is_finite() {
            self.extension = extension.clamp(1.0, 2.0);
        }
        self
    }

    /// Fade the material without changing the selected indicator or labels.
    pub fn surface_alpha(mut self, alpha: f32) -> Self {
        if alpha.is_finite() {
            self.surface_alpha = alpha.clamp(0.0, 1.0);
        }
        self
    }

    /// Width of the illuminated rim in points. Zero removes the rim.
    pub fn stroke_width(mut self, width: f32) -> Self {
        if width.is_finite() {
            self.stroke_width = width.max(0.0);
        }
        self
    }

    /// Use the primary color for the indicator and selected destination.
    pub fn dynamic_color(mut self, enabled: bool) -> Self {
        self.dynamic = enabled;
        self
    }

    /// System text scale, independent of egui's global zoom.
    pub fn font_scale(mut self, scale: f32) -> Self {
        self.font_scale = scale;
        self
    }
}

// PuredThinGlass, specialized for its three constant layers, in straight sRGB.
fn material(color: Color32, dark: bool) -> Color32 {
    let [r, g, b, a] = color.to_srgba_unmultiplied();
    let rgb = [r, g, b].map(|v| v.saturating_sub(if dark { 26 } else { 5 }) as f32 / 255.);
    let mixed = if dark {
        // Luminosity #66565656 with gamut clipping, then overlay #993f3f3f.
        let l = 86. / 255.;
        let delta = l - (0.3 * rgb[0] + 0.59 * rgb[1] + 0.11 * rgb[2]);
        let low = rgb.into_iter().fold(1., f32::min) + delta;
        let high = rgb.into_iter().fold(0., f32::max) + delta;
        rgb.map(|d| {
            let mut c = d + delta;
            if low < 0. {
                c = l + (c - l) * l / (l - low);
            }
            if high > 1. {
                c = l + (c - l) * (1. - l) / (high - l);
            }
            let x = 0.6 * d + 0.4 * c;
            let overlay = if x <= 0.5 {
                2. * x * 63. / 255.
            } else {
                1. - 2. * (1. - x) * 192. / 255.
            };
            0.4 * x + 0.6 * overlay
        })
    } else {
        // Soft light #99ffffff, hard light #66ffffff.
        rgb.map(|d| {
            let soft = if d <= 0.25 {
                ((16. * d - 12.) * d + 4.) * d
            } else {
                d.sqrt()
            };
            0.6 * (0.4 * d + 0.6 * soft) + 0.4
        })
    };
    let [r, g, b] = mixed.map(|x| (x * 255.).round() as u8);
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

// GlassShadows.Float and GlassEdgeStrokes.Middle. Sample their distance
// profiles along the contour normals, outside the captured backdrop.
fn glass_edges(painter: &Painter, contour: &[egui::Pos2], dark: bool, stroke: f32) {
    let density = painter.pixels_per_point();
    let reach = (24. / 3. * density).max(1.);
    // EdgeStrokeDrawing.kt biases both measures by half a physical pixel.
    let bevel = 1.5 * stroke * density + 0.5;
    let width = (stroke * density + 0.5).max(0.75);
    let (primary, secondary) = if dark { (0.4, 0.2) } else { (0.5, 0.3) };
    let light1 = vec2(-0.3, -0.2).normalized();
    let light2 = vec2(0.2, 0.1).normalized();
    let smooth = |x: f32| {
        let t = x.clamp(0., 1.);
        t * t * (3. - 2. * t)
    };
    let distances = [
        reach,
        reach * 0.75,
        reach * 0.5,
        0.5,
        0.25,
        0.,
        -0.2 * bevel,
        -0.4 * bevel,
        -0.6 * bevel,
        -0.8 * bevel,
        -bevel,
    ];
    let profile = distances.map(|d| {
        let coverage = (0.5 - d).clamp(0., 1.);
        let shadow = 0.05 * (1. - d / reach).min(1.).powi(2) * (1. - coverage);
        let depth = smooth(1. + d / bevel);
        let xy2 = (bevel + d).powi(2);
        let normal_xy2 = xy2 / (xy2 + (bevel * bevel - depth * depth).max(0.));
        let flat = 0.1 * smooth(d + width).powi(2);
        (
            d / density,
            (255. * shadow).round() as u8,
            255. * coverage * flat,
            255. * coverage * normal_xy2.powi(2),
        )
    });
    let stride = profile.len() as u32;
    let n = contour.len();
    let mut mesh = Mesh::default();
    mesh.reserve_vertices(n * profile.len());
    mesh.reserve_triangles(n * (profile.len() - 1) * 2);
    for (i, &point) in contour.iter().enumerate() {
        let before = (point - contour[(i + n - 1) % n]).normalized();
        let after = (contour[(i + 1) % n] - point).normalized();
        let normal = (before + after).normalized().rot90();
        let lights = primary * (-normal.y * normal.dot(light1)).max(0.).powi(2)
            + secondary * (normal.y * normal.dot(light2)).max(0.).powi(2);
        for (j, &(d, shadow, flat, bevel_light)) in profile.iter().enumerate() {
            // egui's premultiplied blending adds RGB and attenuates the
            // destination by alpha. This combines the additive rim and shade.
            let white = if stroke > 0.0 {
                (flat + lights * bevel_light).round() as u8
            } else {
                0
            };
            let color = Color32::from_rgba_premultiplied(white, white, white, shadow);
            mesh.colored_vertex(point + normal * d, color);
            if j > 0 {
                let a = i as u32 * stride + j as u32;
                let b = ((i + 1) % n) as u32 * stride + j as u32;
                mesh.add_triangle(a - 1, b - 1, b);
                mesh.add_triangle(a - 1, b, a);
            }
        }
    }
    painter.add(mesh);
}

fn surface(
    painter: &Painter,
    bar: Rect,
    color: Color32,
    dark: bool,
    style: &GlassNavigationBar<'_>,
) {
    if style.surface_alpha <= 0.0 {
        return;
    }
    let mut painter = painter.clone();
    painter.multiply_opacity(style.surface_alpha);
    let radius = style.radius.unwrap_or(bar.height() / 2.);
    let contour = squircle_points_with_extension(bar, radius, style.extension);
    if contour.len() < 3 {
        return;
    }
    if let Some(texture) = style.backdrop_texture {
        let screen = painter.ctx().screen_rect();
        if !screen.is_positive() || !painter.clip_rect().intersects(bar) {
            return;
        }
        let feather = painter.ctx().tessellation_options(|options| {
            if options.feathering {
                options.feathering_size_in_pixels
            } else {
                0.
            }
        }) / painter.pixels_per_point();
        let mut path = egui::epaint::tessellator::Path::default();
        path.add_line_loop(&contour);
        let mut mesh = Mesh::with_texture(texture);
        // Derive UVs from the final positions of both antialiasing rings.
        path.fill_with_uv(
            feather,
            Color32::WHITE,
            texture,
            |pos| ((pos - screen.min) / screen.size()).to_pos2(),
            &mut mesh,
        );
        painter.add(mesh);
        glass_edges(&painter, &contour, dark, style.stroke_width);
        return;
    }
    let shadow = egui::epaint::Shadow {
        blur: 24,
        color: Color32::from_black_alpha(13),
        ..Default::default()
    };
    painter.add(shadow.as_shape(bar, radius.round() as u8));
    painter.add(Shape::convex_polygon(contour, color, Stroke::NONE));
    if style.stroke_width == 0.0 {
        return;
    }
    // Approximate the middle edge stroke with a contour and two highlights.
    let rim = squircle_points_with_extension(
        bar.shrink(style.stroke_width * 0.5),
        radius,
        style.extension,
    );
    if rim.len() < 3 {
        return;
    }
    painter.add(Shape::closed_line(
        rim.clone(),
        Stroke::new(style.stroke_width, Color32::from_white_alpha(26)),
    ));
    for (a, b) in rim.iter().zip(rim.iter().cycle().skip(1)) {
        let normal = (*b - *a).normalized().rot90();
        let opacity = if normal.y < 0. {
            if dark { 0.4 } else { 0.5 }
        } else if dark {
            0.2
        } else {
            0.3
        };
        let alpha = (255. * opacity * normal.y.abs().powi(4)).round() as u8;
        painter.line_segment(
            [*a, *b],
            Stroke::new(style.stroke_width, Color32::from_white_alpha(alpha)),
        );
    }
}

#[derive(Clone, Copy, Default)]
struct Spring {
    value: f32,
    velocity: f32,
}

impl Spring {
    fn at(value: f32) -> Self {
        Self {
            value,
            velocity: 0.,
        }
    }

    // Analytical damped response, retaining velocity when a gesture reverses.
    fn step(&mut self, target: f32, (damping, response): (f32, f32), dt: f32) -> bool {
        let x = self.value - target;
        let v = self.velocity;
        if x == 0. && v == 0. {
            return false;
        }
        let omega = TAU / response;
        let decay = damping * omega;
        let frequency = omega * (1. - damping * damping).sqrt();
        let envelope = (-decay * dt).exp();
        let (s, c) = if frequency == 0. {
            (dt, 1.)
        } else {
            let (s, c) = (frequency * dt).sin_cos();
            (s / frequency, c)
        };
        self.value = target + envelope * (x * c + (v + decay * x) * s);
        self.velocity = envelope * (v * c - (omega * omega * x + decay * v) * s);
        if (self.value - target).abs() < 0.001 && self.velocity.abs() < 0.001 * omega {
            *self = Self::at(target);
            return false;
        }
        true
    }
}

#[derive(Clone, Copy)]
struct Gesture {
    origin: f32,
    last: f32,
    slot: f32,
    grab: f32,
    current: usize,
    following: bool,
}

fn index_at(x: f32, slot: f32, count: usize) -> usize {
    (((x - INSET) / slot) as usize).min(count - 1)
}

fn at_slot(i: usize, slot: f32) -> [f32; 2] {
    let left = EDGE + i as f32 * slot;
    [left, left + slot + 2. * OVERHANG]
}

fn drag_target(
    left: f32,
    width: f32,
    bar: f32,
    delta: f32,
    changed: bool,
    density: f32,
) -> [f32; 2] {
    let start = left.clamp(0., (bar - width).max(0.));
    let end = start + width;
    let trail = if changed {
        0.
    } else {
        (delta.abs() * 4.).min(60. / density)
    };
    [
        if delta > 0. && end < bar {
            start - trail
        } else {
            start
        },
        if delta < 0. && start > 0. {
            end + trail
        } else {
            end
        },
    ]
}

#[derive(Clone, Copy)]
struct Motion {
    edges: [Spring; 2],
    target: [f32; 2],
    specs: [(f32, f32); 2],
    scale: Spring,
    fill: Spring,
    gesture: Option<Gesture>,
    frame: u64,
}

impl Motion {
    fn new(target: [f32; 2]) -> Self {
        Self {
            edges: target.map(Spring::at),
            target,
            specs: [LEAD, TRAIL],
            scale: Spring::at(1.),
            fill: Spring::default(),
            gesture: None,
            frame: u64::MAX,
        }
    }

    fn aim(&mut self, target: [f32; 2], follow: bool, direction: Option<bool>) {
        if self.target == target {
            return;
        }
        self.target = target;
        self.specs = if follow {
            [FOLLOW; 2]
        } else if direction.unwrap_or(target[0] > self.edges[0].value) {
            [TRAIL, LEAD]
        } else {
            [LEAD, TRAIL]
        };
    }

    fn animate(&mut self, ui: &Ui) {
        let frame = ui.ctx().cumulative_frame_nr();
        let held = self.gesture.is_some();
        let scale = if held { 0.9 } else { 1. };
        let fill = if held { 1. } else { 0. };
        if ui.style().animation_time <= 0. {
            self.edges = self.target.map(Spring::at);
            self.scale = Spring::at(scale);
            self.fill = Spring::at(fill);
        } else if self.frame != frame {
            let dt = ui.input(|input| input.stable_dt);
            let mut moving = false;
            for i in 0..2 {
                moving |= self.edges[i].step(self.target[i], self.specs[i], dt);
            }
            moving |= self
                .scale
                .step(scale, if held { (0.99, 0.15) } else { (0.99, 0.3) }, dt);
            moving |= self
                .fill
                .step(fill, if held { (1., 0.2) } else { (0.95, 0.35) }, dt);
            if moving {
                ui.ctx().request_repaint();
            }
        }
        self.frame = frame;
    }
}

pub(crate) fn nav_content(x: f32) -> f32 {
    // Cubic-bezier(0.33,0,0.67,1).
    let mut t = x;
    for _ in 0..3 {
        t -= (t * (0.99 + t * (0.03 - 0.02 * t)) - x) / (0.99 + 0.06 * t * (1. - t));
    }
    t * t * (3. - 2. * t)
}

impl Widget for GlassNavigationBar<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        self.render(ui, None)
    }
}

impl GlassNavigationBar<'_> {
    pub(crate) fn render(self, ui: &mut Ui, mut action: Option<&mut Option<usize>>) -> Response {
        let actions = action.is_some();
        let n = self.labels.len();
        if n == 0 {
            return ui.allocate_response(Vec2::ZERO, Sense::hover());
        }
        let available = ui.available_width();
        let width = if available.is_finite() {
            available.max(0.)
        } else {
            Self::max_width(n) + 2. * self.margin
        };
        let w = (width - 2. * self.margin).max(0.).min(self.limit);
        let slot = (w - 2. * INSET).max(0.) / n as f32;
        let mut height = HEIGHT;
        let label_size = if self.font_scale >= 1.6 { 16. } else { 11. };
        let glyph = |i: usize| self.icons.get(i).copied().unwrap_or("").trim();
        let icon_height = |i: usize| {
            if self.paint_icon.is_some() || !glyph(i).is_empty() {
                ICON
            } else {
                0.
            }
        };
        let captions: Vec<_> = self
            .labels
            .iter()
            .enumerate()
            .map(|(i, label)| {
                if label.is_empty() {
                    return None;
                }
                let mut job = egui::text::LayoutJob::simple(
                    (*label).to_owned(),
                    FontId::proportional(label_size),
                    Color32::PLACEHOLDER,
                    (slot - 2. * OVERHANG).max(1.),
                );
                job.halign = Align::Center;
                // Compensate for egui's rounded glyph advances at footnote size.
                job.sections[0].format.extra_letter_spacing = -0.4;
                job.wrap.max_rows = 2;
                let galley = ui.painter().layout_job(job);
                height = height.max(galley.size().y + icon_height(i) + 12.);
                Some(galley)
            })
            .collect();
        let (rect, mut response) =
            ui.allocate_exact_size(vec2(width, height + self.gap), Sense::hover());
        if slot <= 0. {
            return response;
        }
        let bar = Rect::from_center_size(
            pos2(rect.center().x, rect.top() + height / 2.),
            vec2(w, height),
        );
        let id = response.id.with(("glass", n, actions));
        let mut active = (*self.selected).min(n - 1);
        let mut state = ui
            .data(|data| data.get_temp::<Motion>(id))
            .unwrap_or_else(|| Motion::new(at_slot(active, slot)));
        let (pointer, origin, press, down, release, cancel, key_down, key_up) = ui.input(|i| {
            (
                i.pointer.interact_pos(),
                i.pointer.press_origin(),
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                !i.focused
                    || i.key_pressed(Key::Escape)
                    || i.events.iter().any(|event| {
                        matches!(
                            event,
                            egui::Event::Touch {
                                phase: egui::TouchPhase::Cancel,
                                ..
                            }
                        )
                    }),
                i.key_pressed(Key::Enter) || i.key_pressed(Key::Space),
                i.key_released(Key::Enter) || i.key_released(Key::Space),
            )
        });
        let mut items = Vec::with_capacity(n);
        let mut capture = false;
        let rtl = ui.layout().prefer_right_to_left();
        let visual_index = |i: usize| if rtl { n - 1 - i } else { i };
        let start_edge = if rtl { bar.right() } else { bar.left() };
        let sign = if rtl { -1. } else { 1. };
        for i in 0..n {
            let column = visual_index(i);
            let mut cell = Rect::from_min_size(
                bar.min + vec2(INSET + column as f32 * slot, 0.),
                vec2(slot, height),
            );
            if !actions && column == 0 {
                cell.min.x = bar.left();
            }
            if !actions && column + 1 == n {
                cell.max.x = bar.right();
            }
            let item = ui.interact(
                cell,
                id.with(i),
                if actions {
                    Sense::click()
                } else {
                    Sense::click_and_drag()
                },
            );
            if let Some(fired) = action.as_deref_mut() {
                if !cancel && item.enabled() && item.clicked() {
                    *fired = Some(i);
                }
                items.push(item);
                continue;
            }
            capture |= item.is_pointer_button_down_on();
            // Only same-frame taps bypass gesture capture. Defer egui's
            // synthetic key click until key-up, as in Compose.
            let activate = item.clicked() && !key_down && (!release || press);
            if !cancel && item.enabled() && (activate || (item.has_focus() && key_up)) {
                active = i;
            }
            items.push(item);
        }
        if actions || !ui.is_enabled() || cancel || (!capture && !release) {
            state.gesture = None;
        } else if let Some(pos) = pointer {
            if state.gesture.is_none()
                && press
                && down
                && capture
                && let Some(start) = origin
            {
                let x = sign * (start.x - start_edge);
                let i = index_at(x, slot, n);
                let target = at_slot(i, slot);
                state.aim(target, false, None);
                state.gesture = Some(Gesture {
                    origin: start_edge,
                    last: start.x,
                    slot,
                    grab: x - target[0],
                    current: i,
                    following: false,
                });
            }
            if let Some(mut gesture) = state.gesture {
                let next = index_at(sign * (pos.x - gesture.origin), gesture.slot, n);
                if release {
                    active = next;
                    state.gesture = None;
                } else if down {
                    let delta = sign * (pos.x - gesture.last);
                    let moved = origin.is_some_and(|start| (pos.x - start.x).abs() >= 8.);
                    if (gesture.following || moved) && delta != 0. {
                        let changed = gesture.current != next;
                        let target = drag_target(
                            sign * (pos.x - start_edge) - gesture.grab,
                            slot + 2. * OVERHANG,
                            w,
                            delta,
                            changed,
                            ui.ctx().pixels_per_point(),
                        );
                        state.aim(target, !changed, Some(delta > 0.));
                        gesture.following = true;
                    }
                    gesture.current = next;
                    gesture.last = pos.x;
                    state.gesture = Some(gesture);
                } else {
                    state.gesture = None;
                }
            }
        }
        if !actions && ui.is_enabled() && *self.selected != active {
            *self.selected = active;
            response.mark_changed();
        }
        if state.gesture.is_none() {
            state.aim(at_slot(active, slot), false, None);
        }
        state.animate(ui);
        ui.data_mut(|data| data.insert_temp(id, state));

        let p = Palette::of(ui);
        let body = self
            .backdrop
            .map_or(p.surface_container, |c| material(c, p.dark));
        surface(ui.painter(), bar, body, p.dark, &self);
        let left = state.edges[0].value.clamp(EDGE, w - EDGE);
        let right = state.edges[1].value.clamp(left, w - EDGE);
        let (left, right) = if rtl {
            (w - right, w - left)
        } else {
            (left, right)
        };
        let chip = Rect::from_min_max(
            bar.min + vec2(left, EDGE),
            bar.min + vec2(right, height - EDGE),
        );
        let chip = Rect::from_center_size(chip.center(), chip.size() * state.scale.value);
        let tint = if self.dynamic {
            p.primary
        } else if p.dark {
            Color32::WHITE
        } else {
            Color32::BLACK
        };
        let alpha = if p.dark { 0.12..=0.26 } else { 0.06..=0.16 };
        if !actions {
            fill_squircle(
                ui.painter(),
                chip,
                chip.height() / 2.,
                tint.gamma_multiply(egui::lerp(alpha.clone(), state.fill.value)),
            );
        }
        let duration = if ui.style().animation_time > 0. {
            0.15
        } else {
            0.
        };
        for (i, (item, caption)) in items.into_iter().zip(captions).enumerate() {
            let selected = !actions && i == active;
            item.widget_info(|| {
                if actions {
                    return WidgetInfo::labeled(WidgetType::Button, item.enabled(), self.labels[i]);
                }
                WidgetInfo::selected(
                    WidgetType::RadioButton,
                    item.enabled(),
                    selected,
                    self.labels[i],
                )
            });
            let held = if actions {
                item.is_pointer_button_down_on() && item.enabled()
            } else {
                state.gesture.is_some_and(|g| g.current == i)
            };
            let animate = |id, on| {
                ui.ctx()
                    .animate_bool_with_time_and_easing(id, on, duration, nav_content)
            };
            let mut color = p.on_background;
            if self.dynamic {
                color = color.lerp_to_gamma(p.primary, animate(item.id.with("tint"), selected));
            }
            let strength = animate(item.id.with("press"), held);
            if actions && strength > 0. {
                let r = item.rect.expand2(vec2(OVERHANG, -EDGE));
                fill_squircle(
                    ui.painter(),
                    r,
                    r.height() / 2.,
                    tint.gamma_multiply(*alpha.end() * strength),
                );
            }
            let press_alpha = 1. - 0.4 * strength;
            color = color.gamma_multiply(press_alpha);
            let painter = ui.painter_at(item.rect);
            // Compose measures the weighted row in physical pixels, then
            // rounds each child's center within those measured slot edges.
            let ppp = ui.pixels_per_point();
            let edge = |n: usize| ((bar.left() + INSET + n as f32 * slot) * ppp).round();
            let column = visual_index(i);
            let x = ((edge(column) + edge(column + 1)) * 0.5).ceil() / ppp;
            let text_h = caption
                .as_ref()
                .map_or(0., |g| label_size * 1.12 * g.rows.len() as f32);
            let center = pos2(x, bar.center().y - text_h / 2.);
            let icon = Rect::from_center_size(center, Vec2::splat(ICON));
            if let Some(draw) = &self.paint_icon {
                draw(&painter, i, icon, color, selected);
            } else if !glyph(i).is_empty() {
                painter.text(
                    center,
                    Align2::CENTER_CENTER,
                    glyph(i),
                    FontId::proportional(ICON),
                    color,
                );
            }
            if icon_height(i) > 0.
                && let Some(badge) = self.badges.get(i)
            {
                // BadgedBox is inside the pressed graphics layer. Its own
                // error color is independent of the animated icon tint.
                let opacity = ui.opacity();
                ui.multiply_opacity(press_alpha);
                if rtl {
                    let size = badge.size(ui);
                    let origin = icon.left_top() + Badges::overlap(size.x) - size;
                    badge.paint(ui, Rect::from_min_size(origin, size));
                } else {
                    badge.paint_on(ui, icon);
                }
                ui.set_opacity(opacity);
            }
            if let Some(g) = caption {
                let center = pos2(x, bar.center().y + icon_height(i) / 2.);
                painter.galley(center - g.rect.center().to_vec2(), g, color);
            }
            if item.has_focus() && !item.hovered() {
                let r = Rect::from_center_size(pos2(x, bar.center().y), vec2(slot, height - 10.));
                painter.add(Shape::closed_line(
                    squircle_points(r, height / 2.),
                    Stroke::new(1_f32, p.primary),
                ));
            }
            response |= item;
        }
        response.with_new_rect(rect)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badges_share_the_icon_anchor_and_do_not_move_the_five_destinations() {
        let labels = ["Home", "Icon", "Color", "TextStyle", "Settings"];
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(420., 120.));
        for (palette, badge_color) in [
            (Palette::LIGHT, Color32::from_rgb(0xe9, 0x46, 0x34)),
            (Palette::DARK, Color32::from_rgb(0xf1, 0x25, 0x22)),
        ] {
            let ctx = egui::Context::default();
            palette.apply(&ctx);
            let render = |badges| {
                let mut selected = 0;
                let mut bounds = Rect::NOTHING;
                let icons = std::cell::RefCell::new([Rect::NOTHING; 5]);
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default()
                            .frame(egui::Frame::NONE)
                            .show(ctx, |ui| {
                                let mut bar = GlassNavigationBar::new(&mut selected, &labels)
                                    .icon_painter(|_, i, rect, _, _| icons.borrow_mut()[i] = rect);
                                if badges {
                                    bar = bar
                                        .badge(1, Badge::new("8"))
                                        .badge(3, Badge::dot())
                                        .badge(usize::MAX, Badge::dot());
                                }
                                bounds = ui.add(bar).rect;
                                assert_eq!(ui.opacity(), 1.);
                            });
                    },
                );
                let shapes = output
                    .shapes
                    .iter()
                    .filter_map(|entry| {
                        if let Shape::Path(path) = &entry.shape
                            && path.fill == badge_color
                        {
                            return Some(Rect::from_points(&path.points));
                        }
                        None
                    })
                    .collect::<Vec<_>>();
                (bounds, icons.into_inner(), shapes)
            };
            let (plain, icons, empty) = render(false);
            let (bar, anchors, badges) = render(true);
            assert_eq!(bar, plain);
            assert_eq!(anchors, icons);
            assert!(empty.is_empty());
            assert_eq!(badges.len(), 2);
            assert!(badges[0].width() >= 16.);
            assert!((badges[0].height() - 16.).abs() < 0.001);
            assert!(
                badges[0]
                    .min
                    .distance(anchors[1].right_top() - vec2(12., 2.))
                    < 0.001
            );
            assert!((badges[1].size() - Vec2::splat(6.)).length() < 0.001);
            assert!(
                badges[1]
                    .min
                    .distance(anchors[3].right_top() - vec2(6., 0.))
                    < 0.001
            );
        }
    }

    #[test]
    fn glass_uses_screen_uvs_and_the_same_icon_tint_in_each_slot() {
        let labels = ["Home", "Icon", "Color", "TextStyle", "Settings"];
        let texture = TextureId::User(42);
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(400., 120.));
        for (palette, mut active) in [(Palette::LIGHT, 0), (Palette::DARK, 4)] {
            let ctx = egui::Context::default();
            palette.apply(&ctx);
            let icons = std::cell::RefCell::new(Vec::new());
            let input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                icons.borrow_mut().clear();
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        ui.add(
                            GlassNavigationBar::new(&mut active, &labels)
                                .backdrop_texture(texture)
                                .icon_painter(|_, i, rect, color, selected| {
                                    icons.borrow_mut().push((i, rect, color, selected));
                                }),
                        );
                    });
            });
            assert_eq!(icons.borrow().len(), 5);
            for &(i, rect, color, selected) in icons.borrow().iter() {
                assert_eq!(selected, i == active);
                assert_eq!(color, palette.on_background);
                assert!((rect.width() - 25.).abs() < 0.01);
                // 24dp outer margin, 8dp inset and five equal 67.2dp slots.
                assert_eq!(rect.center().x, [66., 133., 200., 268., 335.][i]);
                assert!((rect.center().y - 20.5).abs() < 2.);
            }
            let jobs = ctx.tessellate(output.shapes, output.pixels_per_point);
            let mesh = jobs
                .iter()
                .find_map(|job| match &job.primitive {
                    egui::epaint::Primitive::Mesh(mesh) if mesh.texture_id == texture => Some(mesh),
                    _ => None,
                })
                .expect("textured glass capsule");
            assert!(
                mesh.vertices
                    .iter()
                    .any(|v| v.color == Color32::TRANSPARENT)
            );
            assert!(mesh.vertices.iter().any(|v| v.color == Color32::WHITE));
            for v in &mesh.vertices {
                let pos = screen.min + v.uv.to_vec2() * screen.size();
                assert!(pos.distance(v.pos) < 0.001);
            }
        }
    }

    #[test]
    fn preview_does_not_commit_until_release_and_escape_cancels() {
        use egui::{Event, Modifiers, PointerButton, RawInput};
        let context = egui::Context::default();
        let mut selection = 0;
        let mut frame = |events| {
            let mut result = None;
            let _ = context.run(
                RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(408., 320.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.style_mut().animation_time = 0.;
                        let r = ui.add(
                            GlassNavigationBar::new(&mut selection, &["A", "B", "C"])
                                .icons(&["1", "2", "3"]),
                        );
                        result = Some((r.rect, selection, r.changed()));
                    });
                },
            );
            result.unwrap()
        };
        let (rect, _, _) = frame(vec![]);
        assert_eq!(rect.height(), 75.);
        let first = rect.left_top() + vec2(72., 27.);
        let last = rect.right_top() + vec2(-72., 27.);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(vec![Event::PointerMoved(first), button(first, true)]);
        assert_eq!(frame(vec![Event::PointerMoved(last)]), (rect, 0, false));
        assert_eq!(frame(vec![button(last, false)]), (rect, 2, true));
        frame(vec![Event::PointerMoved(first), button(first, true)]);
        frame(vec![Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        assert_eq!(frame(vec![button(first, false)]), (rect, 2, false));
    }

    #[test]
    fn equal_slots_reach_both_outer_insets() {
        let bar = 392. - 48.;
        let slot = (bar - 16.) / 4.;
        assert_eq!(GlassNavigationBar::max_width(3), 262.);
        assert_eq!(GlassNavigationBar::max_width(5), 344.);
        assert_eq!(at_slot(0, slot), [3., 95.]);
        assert_eq!(at_slot(3, slot), [249., 341.]);
        assert_eq!(index_at(-200., slot, 4), 0);
        assert_eq!(index_at(90., slot, 4), 1);
        assert_eq!(index_at(500., slot, 4), 3);
    }

    #[test]
    fn drag_trail_caps_physical_pixels_and_stops_at_edges() {
        assert_eq!(drag_target(100., 80., 300., 30., false, 2.), [70., 180.]);
        assert_eq!(drag_target(100., 80., 300., -5., false, 2.), [100., 200.]);
        assert_eq!(drag_target(100., 80., 300., -5., true, 2.), [100., 180.]);
        assert_eq!(drag_target(250., 80., 300., 5., false, 2.), [220., 300.]);
    }

    #[test]
    fn retarget_preserves_speed_and_critical_follow_settles() {
        let mut state = Motion::new([3., 95.]);
        state.aim([85., 177.], false, None);
        assert_eq!(state.specs, [TRAIL, LEAD]);
        assert!(state.edges[0].step(85., TRAIL, 0.05));
        let old = state.edges[0].value;
        state.aim([3., 95.], false, None);
        assert_eq!(state.specs, [LEAD, TRAIL]);
        state.edges[0].step(3., LEAD, 0.001);
        assert!(state.edges[0].value > old);
        assert!(!state.edges[0].step(3., FOLLOW, 1.));
        assert_eq!(state.edges[0].value, 3.);
    }

    #[test]
    fn navigation_material_options_preserve_the_default_capsule_and_allow_flat_edges() {
        let ctx = egui::Context::default();
        let texture = TextureId::User(7);
        let vertices = |radius: Option<f32>, extension: f32, alpha: f32| {
            let result = ctx.run(Default::default(), |ctx| {
                let mut selected = 0;
                let mut style = GlassNavigationBar::new(&mut selected, &["A", "B"])
                    .backdrop_texture(texture)
                    .corner_extension(extension)
                    .surface_alpha(alpha)
                    .stroke_width(0.);
                if let Some(radius) = radius {
                    style = style.corner_radius(radius);
                }
                let rect = Rect::from_min_size(pos2(10., 10.), vec2(300., 54.));
                surface(
                    &ctx.layer_painter(egui::LayerId::background()),
                    rect,
                    Color32::BLACK,
                    false,
                    &style,
                );
            });
            result
                .shapes
                .into_iter()
                .find_map(|s| {
                    if let Shape::Mesh(m) = s.shape
                        && m.texture_id == texture
                    {
                        Some(m.vertices.clone())
                    } else {
                        None
                    }
                })
                .unwrap_or_default()
        };
        let default = vertices(None, DEFAULT_EXTENSION, 1.);
        let half = vertices(Some(27.), DEFAULT_EXTENSION, 1.);
        assert_eq!(default, half);
        assert_ne!(default, vertices(Some(27.), 2., 1.));
        assert!(vertices(Some(0.), 1., 1.).len() < default.len());
        assert!(vertices(None, DEFAULT_EXTENSION, 0.).is_empty());
    }

    #[test]
    fn material_uses_three_ordered_layers() {
        assert_eq!(material(Color32::BLACK, false), Color32::from_gray(102));
        assert_eq!(material(Color32::BLACK, true), Color32::from_gray(24));
        assert_eq!(material(Color32::WHITE, false), Color32::from_gray(253));
    }
}
