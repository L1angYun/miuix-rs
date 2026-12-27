// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::alignment::{Obstruction, Spring};
use super::*;
use egui::{Galley, Mesh, Pos2, epaint::Vertex};
use std::sync::Arc;

/// Critically damped Folme spring. Keep velocity on a reversal and advance once
/// even when egui requests another layout pass in this frame.
pub(super) fn spring(ui: &Ui, id: Id, visible: bool, response: f32) -> f32 {
    let target = if visible { 1_f32 } else { 0. };
    let frame = ui.ctx().cumulative_frame_nr();
    let dt = ui.input(|i| i.stable_dt);
    let animate = ui.style().animation_time > 0.;
    let motion = ui.data_mut(|d| {
        let (motion, last) = d.get_temp_mut_or_insert_with(id, || (Spring::at(target), frame));
        if !animate || !dt.is_finite() {
            *motion = Spring::at(target);
        } else if *last != frame {
            motion.step(target, response, dt);
        }
        *last = frame;
        *motion
    });
    if motion.active(target) {
        ui.ctx().request_repaint();
    }
    unit(motion.value)
}

struct TitleLayer {
    bar: Rect,
    bounds: Rect,
    y: f32,
    align: f32,
    opacity: f32,
    blur: f32,
}

pub(super) struct Titles {
    title: Arc<Galley>,
    subtitle: Option<Arc<Galley>>,
}

impl Titles {
    fn width(&self) -> f32 {
        self.title
            .size()
            .x
            .max(self.subtitle.as_ref().map_or(0., |s| s.size().x))
    }

    pub(super) fn height(&self) -> f32 {
        self.title.size().y + self.subtitle.as_ref().map_or(0., |s| s.size().y)
    }
}

impl GlassTopAppBar<'_> {
    pub(super) fn large(&self, ui: &Ui) -> Option<Titles> {
        let width = ui.available_width() - 2. * TITLE_INSET;
        (self.expandable && width > 0.).then(|| self.layout(ui, width, true))
    }

    fn layout(&self, ui: &Ui, width: f32, large: bool) -> Titles {
        let p = Palette::of(ui);
        let line = |text: &str, size, color| {
            crate::typography::app_bar_line(ui, text, size, color, width, large)
        };
        Titles {
            title: if large {
                line(self.large_title, 32., p.on_surface)
            } else {
                line(self.title, 20., p.on_surface)
            },
            subtitle: (!self.subtitle.is_empty())
                .then(|| line(self.subtitle, 14., p.foreground_variant)),
        }
    }

    pub(super) fn titles(
        &self,
        ui: &Ui,
        bar: Rect,
        mut bounds: Rect,
        limit: f32,
        large: Option<Titles>,
        fraction: f32,
    ) {
        let fade = unit(fraction * 3.);
        let visible = !self.expandable || fade >= 1.;
        let compact = spring(
            ui,
            ui.id().with("compact"),
            visible,
            if visible { 0.3 } else { 0.15 },
        );
        let obstruction = Obstruction::measure(ui, bounds.width(), limit);
        let width = bounds.width().min(obstruction.width());
        if ui.layout().prefer_right_to_left() {
            bounds.min.x = bounds.max.x - width;
        } else {
            bounds.max.x = bounds.min.x + width;
        }
        if bounds.width() > 0. && compact > 0. && (limit > 0. || obstruction.alpha() > 0.001) {
            let group = self.layout(ui, bounds.width(), false);
            obstruction.remember(ui, group.width(), group.title.elided);
            let density = ui.pixels_per_point();
            let px = |n: f32| (n * density).round() as i32;
            let left = (px(bar.width()) - px(group.width())) / 2;
            let centered = self.obstruction.is_none()
                && left >= px(bounds.left() - bar.left())
                && left + px(group.width()) <= px(bounds.right() - bar.left());
            let (align, y) = if self.expandable {
                (
                    spring(ui, ui.id().with("center"), centered, 0.35),
                    self.top + (ROW - group.height()) * 0.5,
                )
            } else {
                (
                    alignment::position(ui, centered),
                    (px(self.top) + px(ROW) / 2 - px(group.height()) / 2) as f32 / density,
                )
            };
            self.paint_text(
                ui,
                group,
                TitleLayer {
                    bar,
                    bounds,
                    y: bar.top() + y + 20. * (1. - compact),
                    align,
                    opacity: compact * obstruction.alpha(),
                    blur: (1. - compact).max(obstruction.blur()) * 0.5,
                },
            );
        } else {
            obstruction.remember(ui, 0., false);
        }
        if let Some(group) = large.filter(|_| fade < 1.) {
            let y = bar.top() + self.top + ROW - fraction * group.height();
            self.paint_text(
                ui,
                group,
                TitleLayer {
                    bar,
                    bounds: bar.shrink2(vec2(TITLE_INSET, 0.)),
                    y,
                    align: 0.,
                    opacity: 1. - fade,
                    blur: fade,
                },
            );
        }
    }

    fn paint_text(&self, ui: &Ui, group: Titles, layer: TitleLayer) {
        let TitleLayer {
            bar,
            bounds,
            mut y,
            align,
            opacity,
            blur,
        } = layer;
        let alpha = self.title_alpha * opacity;
        let clip = if self.expandable { bounds } else { bar };
        if alpha <= 0. || !ui.is_rect_visible(clip) {
            return;
        }
        let radius = self.title_blur * blur;
        let filter = self.buttons.filter.filter(|_| radius > 0.1);
        let slot = filter.map(|_| ui.painter().add(Shape::Noop));
        let mut painter = ui.painter_at(clip);
        // The host filter uses radius = 18 * (1 - opacity). Compensate in the
        // isolated layer so the final text follows its independent alpha.
        let factor = (1. - radius / 18.).clamp(alpha, 1.);
        if filter.is_some() {
            painter.set_opacity(alpha / factor);
        } else {
            painter.multiply_opacity(alpha);
        }
        let density = ui.pixels_per_point();
        let px = |n: f32| (n * density).round() as i32;
        let group_width = px(group.width());
        let center = (px(bar.width()) - group_width) / 2;
        for line in std::iter::once(group.title).chain(group.subtitle) {
            let start = if ui.layout().prefer_right_to_left() {
                bounds.right() - line.size().x
            } else {
                bounds.left()
            };
            let x = if self.expandable {
                egui::lerp(start..=bar.center().x - line.size().x / 2., align)
            } else {
                // Center the group and each line with separate pixel divisions.
                let stop = center + (group_width - px(line.size().x)) / 2;
                // Round the logical leading edge. An egui galley can retain
                // fractional advances even when the measured slot is integral.
                let offset = if ui.layout().prefer_right_to_left() {
                    line.size().x
                } else {
                    0.
                };
                let start = px(start + offset - bar.left()) as f32;
                let stop = (stop + px(offset)) as f32;
                bar.left() + egui::lerp(start..=stop, align).round() / density - offset
            };
            let pos = pos2(
                x - line.rect.left(),
                y + crate::typography::app_bar_baseline(ui, &line),
            );
            y += line.size().y;
            if filter.is_none() && radius > 0.5 {
                // A small separable kernel keeps ordinary egui renderers usable
                // without allocating a CPU copy of the glyph atlas.
                for dx in -1..=1 {
                    for dy in -1..=1 {
                        let mut tap = painter.clone();
                        let weight = |i| if i == 0 { 0.5 } else { 0.25 };
                        tap.multiply_opacity(weight(dx) * weight(dy));
                        let delta = vec2(dx as f32, dy as f32) * (0.5 * radius);
                        if !crate::typography::mask::heading(
                            &tap,
                            &line,
                            pos2(x, y - line.size().y) + delta,
                        ) {
                            tap.galley(pos + delta, line.clone(), Color32::WHITE);
                        }
                    }
                }
            } else if !crate::typography::mask::heading(&painter, &line, pos2(x, y - line.size().y))
            {
                painter.galley(pos, line, Color32::WHITE);
            }
        }
        if let (Some(filter), Some(slot)) = (filter, slot) {
            filter(ui, slot, clip, factor);
        }
    }

    pub(super) fn band(
        &self,
        ui: &Ui,
        rect: Rect,
        covered: f32,
        extra: f32,
        opacity: f32,
    ) -> Shape {
        let screen = ui.ctx().screen_rect();
        let texture = self
            .progressive_texture
            .or(self.backdrop)
            .filter(|_| self.progressive && screen.is_positive());
        let height = if texture.is_some() {
            covered
        } else {
            rect.height()
        } + self.overhang;
        let band = Rect::from_min_size(rect.min, vec2(rect.width(), height));
        let color = self.band_color.unwrap_or_else(|| Palette::of(ui).surface);
        let mut mask = Mesh::default();
        let mut stop = |distance: f32, alpha: f32| {
            strip(
                &mut mask,
                band,
                distance,
                color.gamma_multiply(alpha * opacity),
                None,
            );
        };
        if let Some(texture) = texture {
            let mut image = Mesh::with_texture(texture);
            if self.progressive_texture.is_some() {
                let uv = egui::emath::RectTransform::from_to(
                    screen,
                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                );
                image.add_rect_with_uv(
                    band,
                    uv.transform_rect(band),
                    Color32::WHITE.gamma_multiply(opacity),
                );
            } else {
                let start = (extra / height).clamp(0., 0.95);
                for i in 0..=16 {
                    let t = i as f32 / 16.;
                    let strength = 1. - unit((t - start) / (1. - start)).powf(0.6);
                    strip(
                        &mut image,
                        band,
                        t * height,
                        Color32::WHITE.gamma_multiply(strength * opacity),
                        Some(screen),
                    );
                }
            }
            for (t, a) in [
                (0., 0.56),
                (0.25, 0.48),
                (0.5, 0.34),
                (0.75, 0.16),
                (0.9, 0.05),
                (1., 0.),
            ] {
                stop(t * height, a);
            }
            Shape::Vec(vec![Shape::mesh(image), Shape::mesh(mask)])
        } else {
            // Only the last 36 points and the overhang fade, even with tall tabs.
            let fade = 36. + self.overhang;
            let start = (height - fade).max(0.);
            if start > 0. {
                stop(0., 0.9);
            }
            for i in 0..=16 {
                let t = i as f32 / 16.;
                let smoother = t * t * t * (t * (t * 6. - 15.) + 10.);
                stop(start + t * fade, 0.9 * (1. - smoother));
            }
            Shape::mesh(mask)
        }
    }
}

fn strip(mesh: &mut Mesh, band: Rect, y: f32, color: Color32, screen: Option<Rect>) {
    let n = mesh.vertices.len() as u32;
    for x in [band.left(), band.right()] {
        let pos = pos2(x, band.top() + y);
        let uv = screen.map_or(egui::epaint::WHITE_UV, |s| {
            ((pos - s.min) / s.size()).to_pos2()
        });
        mesh.vertices.push(Vertex { pos, uv, color });
    }
    if n > 0 {
        mesh.add_triangle(n - 2, n - 1, n);
        mesh.add_triangle(n, n - 1, n + 1);
    }
}
