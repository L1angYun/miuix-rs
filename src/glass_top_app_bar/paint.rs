// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::alignment::{Obstruction, Spring};
use super::*;
use egui::{Mesh, Pos2, epaint::Vertex};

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

impl GlassTopAppBar<'_> {
    pub(super) fn large(&self, ui: &Ui) -> Option<Titles> {
        if !self.expandable {
            return None;
        }
        let width = ui.available_width() - 2. * platform_dp(ui, TITLE_INSET);
        (width > 0.).then(|| Titles::layout(ui, self.large_title, self.subtitle, width, true))
    }

    pub(super) fn titles(
        &self,
        ui: &Ui,
        mut bar: Rect,
        mut bounds: Rect,
        limit: f32,
        large: Option<Titles>,
        fraction: f32,
    ) -> Rect {
        let fade = unit(fraction * 3.);
        let visible = !self.expandable || fade >= 1.;
        let compact = alignment::compact(ui, ui.id().with("compact"), visible);
        let obstruction = Obstruction::measure(ui, bounds.width(), limit);
        let width = bounds.width().min(obstruction.width());
        if ui.layout().prefer_right_to_left() {
            bounds.min.x = bounds.max.x - width;
        } else {
            bounds.max.x = bounds.min.x + width;
        }
        // TopAppBarLayout measures and aligns the compact title even at
        // zero opacity. A later scroll reveals the transition already in flight.
        if width > 0. {
            let mut group = Titles::layout(ui, self.title, self.subtitle, width, false);
            // Pinned titles also snap against the measured window obstruction.
            group.pixel_snap |= !self.expandable;
            obstruction.remember(ui, group.width(), group.elided());
            let centered = self.obstruction.is_none() && group.can_center(ui, bar, bounds);
            let align = alignment::position(ui, ui.id().with("center"), centered, false);
            let top = group.compact_top(ui, ROW);
            let bottom = bar.top() + self.top + top + group.height() + self.bottom_padding(ui);
            bar.max.y = bar.bottom().max(bottom);
            if compact > 0. && obstruction.alpha() > 0.001 {
                self.paint_text(
                    ui,
                    group,
                    TitleLayer {
                        bar,
                        bounds,
                        y: bar.top()
                            + self.top
                            + top
                            + 20. * (1. - compact) / ui.pixels_per_point(),
                        align,
                        opacity: compact * obstruction.alpha(),
                        blur: (1. - compact).max(obstruction.blur()) * 0.5,
                    },
                );
            }
        } else {
            obstruction.remember(ui, 0., false);
            alignment::position(ui, ui.id().with("center"), false, false);
        }
        if let Some(group) = large.filter(|_| fade < 1.) {
            let y = bar.top() + self.top + group.expanded_top(ui, fraction);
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
        bar
    }

    fn paint_text(&self, ui: &Ui, group: Titles, layer: TitleLayer) {
        let TitleLayer {
            bar,
            bounds,
            y,
            align,
            opacity,
            blur,
        } = layer;
        let alpha = self.title_alpha * opacity;
        let clip = bar;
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
        group.lines(ui, bar, bounds, y, align, |line, top| {
            if filter.is_none() && radius > 0.5 {
                // A small separable kernel keeps ordinary egui renderers usable
                // without allocating a CPU copy of the glyph atlas.
                for dx in -1..=1 {
                    for dy in -1..=1 {
                        let mut tap = painter.clone();
                        let weight = |i| if i == 0 { 0.5 } else { 0.25 };
                        tap.multiply_opacity(weight(dx) * weight(dy));
                        let delta = vec2(dx as f32, dy as f32) * (0.5 * radius);
                        line.paint(ui, &tap, top + delta);
                    }
                }
            } else {
                line.paint(ui, &painter, top);
            }
        });
        if let (Some(filter), Some(slot)) = (filter, slot) {
            filter(ui, slot, clip, factor);
        }
    }

    fn band_texture(&self, ui: &Ui) -> Option<TextureId> {
        self.progressive_texture
            .or(self.backdrop)
            .filter(|_| self.progressive && ui.ctx().screen_rect().is_positive())
    }

    pub(super) fn band_rect(&self, ui: &Ui, rect: Rect, covered: f32) -> Rect {
        let height = if self.band_texture(ui).is_some() {
            covered + self.overhang.max(Self::PROGRESSIVE_BLUR_OVERHANG)
        } else {
            rect.height() + self.overhang
        }
        .round_to_pixels(ui.pixels_per_point());
        Rect::from_min_size(rect.min, vec2(rect.width(), height))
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
        let texture = self.band_texture(ui);
        let band = self.band_rect(ui, rect, covered);
        let height = band.height();
        // The backdrop scrim uses colorScheme.surface. Palette.surface is
        // the legacy surfaceVariant role and lightens a dark page.
        let color = self
            .band_color
            .unwrap_or_else(|| Palette::of(ui).page_surface);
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
                    let strength = 1. - unit((t - start) / (1. - start));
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
