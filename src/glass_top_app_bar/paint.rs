// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{Galley, Mesh, Pos2, epaint::Vertex, text::LayoutJob};
use std::{f32::consts::TAU, sync::Arc};

/// Critically damped Folme spring. Keep velocity on a reversal and advance once
/// even when egui requests another layout pass in this frame.
pub(super) fn spring(ui: &Ui, id: Id, visible: bool, response: f32) -> f32 {
    let target = if visible { 1_f32 } else { 0. };
    let frame = ui.ctx().cumulative_frame_nr();
    let dt = ui.input(|i| i.stable_dt);
    let animate = ui.style().animation_time > 0.;
    let (value, speed, _) = ui.data_mut(|d| {
        let state = d.get_temp_mut_or_insert_with(id, || (target, 0_f32, frame));
        if !animate || !dt.is_finite() {
            *state = (target, 0., frame);
        } else if state.2 != frame {
            let w = TAU / response;
            let delta = state.0 - target;
            let shift = (state.1 + w * delta) * dt;
            let decay = (-w * dt).exp();
            *state = (
                target + (delta + shift) * decay,
                (state.1 - w * shift) * decay,
                frame,
            );
            if (state.0 - target).abs() < 0.0005 && state.1.abs() < w * 0.0005 {
                *state = (target, 0., frame);
            }
        }
        *state
    });
    if value != target || speed != 0. {
        ui.ctx().request_repaint();
    }
    unit(value)
}

pub(super) struct Titles {
    large: bool,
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
            let font = FontId::proportional(size);
            if large {
                let mut job = LayoutJob::simple(text.to_owned(), font, color, width);
                if ui.layout().prefer_right_to_left() {
                    job.halign = Align::Max;
                }
                ui.painter().layout_job(job)
            } else {
                let mut job = LayoutJob::simple_singleline(text.to_owned(), font, color);
                job.wrap.max_rows = 1;
                job.wrap.max_width = width;
                job.wrap.break_anywhere = true;
                ui.painter().layout_job(job)
            }
        };
        Titles {
            large,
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
        bounds: Rect,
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
        if bounds.width() > 0. && compact > 0. {
            let group = self.layout(ui, bounds.width(), false);
            let centered = self.obstruction.is_none()
                && bar.center().x - group.width() * 0.5 >= bounds.left()
                && bar.center().x + group.width() * 0.5 <= bounds.right();
            let align = spring(ui, ui.id().with("center"), centered, 0.35);
            let y = bar.top() + self.top + (ROW - group.height()) * 0.5 + 20. * (1. - compact);
            self.paint_text(ui, group, bounds, pos2(bar.center().x, y), align, compact);
        }
        if let Some(group) = large.filter(|_| fade < 1.) {
            let y = bar.top() + self.top + ROW - fraction * group.height();
            self.paint_text(
                ui,
                group,
                bar.shrink2(vec2(TITLE_INSET, 0.)),
                pos2(bar.center().x, y),
                0.,
                1. - fade,
            );
        }
    }

    fn paint_text(
        &self,
        ui: &Ui,
        group: Titles,
        bounds: Rect,
        origin: Pos2,
        align: f32,
        opacity: f32,
    ) {
        let alpha = self.title_alpha * opacity;
        if alpha <= 0. || !ui.is_rect_visible(bounds) {
            return;
        }
        let radius = self.title_blur * (1. - opacity) * if group.large { 1. } else { 0.5 };
        let filter = self.buttons.filter.filter(|_| radius > 0.1);
        let slot = filter.map(|_| ui.painter().add(Shape::Noop));
        let mut painter = ui.painter_at(bounds);
        // The host filter uses radius = 18 * (1 - opacity). Compensate in the
        // isolated layer so the final text follows its independent alpha.
        let factor = (1. - radius / 18.).clamp(alpha, 1.);
        if filter.is_some() {
            painter.set_opacity(alpha / factor);
        } else {
            painter.multiply_opacity(alpha);
        }
        let mut y = origin.y;
        for line in std::iter::once(group.title).chain(group.subtitle) {
            let start = if ui.layout().prefer_right_to_left() {
                bounds.right() - line.size().x
            } else {
                bounds.left()
            };
            let x = egui::lerp(start..=origin.x - line.size().x / 2., align);
            let pos = pos2(x - line.rect.left(), y);
            y += line.size().y;
            if filter.is_none() && radius > 0.5 {
                // A small separable kernel keeps ordinary egui renderers usable
                // without allocating a CPU copy of the glyph atlas.
                for dx in -1..=1 {
                    for dy in -1..=1 {
                        let mut tap = painter.clone();
                        let weight = |i| if i == 0 { 0.5 } else { 0.25 };
                        tap.multiply_opacity(weight(dx) * weight(dy));
                        tap.galley(
                            pos + vec2(dx as f32, dy as f32) * (0.5 * radius),
                            line.clone(),
                            Color32::WHITE,
                        );
                    }
                }
            } else {
                painter.galley(pos, line, Color32::WHITE);
            }
        }
        if let (Some(filter), Some(slot)) = (filter, slot) {
            filter(ui, slot, bounds, factor);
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
