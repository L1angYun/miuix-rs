// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::alignment::{Obstruction, Spring};
use super::*;

/// GlassMotion.headerBandFade and topBarButtonFloat share a target and
/// transition clock. A new overlap starts from both current alpha values.
#[derive(Clone, Copy)]
struct FloatTransition {
    from: [f32; 2],
    target: f32,
    start: f64,
}

pub(super) fn float_progress(ui: &Ui, id: Id, floating: bool) -> [f32; 2] {
    let now = ui.input(|i| i.time);
    let animate = ui.style().animation_time > 0.;
    let target = f32::from(floating);
    let initial = FloatTransition {
        from: [target; 2],
        target,
        start: now,
    };
    ui.data_mut(|data| {
        let state = data.get_temp_mut_or_insert_with(id, || initial);
        if !animate {
            *state = initial;
        }
        if state.from == [state.target; 2] && state.target == target {
            return state.from;
        }
        let elapsed = (now - state.start) as f32;
        let sample =
            |from, duration: f32| egui::lerp(from..=state.target, unit(elapsed / duration));
        let current = [sample(state.from[0], 0.1), sample(state.from[1], 0.35)];
        if state.target != target || current == [target; 2] {
            *state = FloatTransition {
                from: current,
                ..initial
            };
        }
        current
    })
}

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
    fn title_group(&self, ui: &Ui, width: f32, large: bool) -> Titles {
        let text = if large { self.large_title } else { self.title };
        let title = self
            .title_colors
            .map(|[compact, expanded, _]| if large { expanded } else { compact });
        Titles::colored(
            ui,
            text,
            self.subtitle,
            width,
            large,
            title,
            self.title_colors.map(|c| c[2]),
        )
    }

    pub(super) fn large(&self, ui: &Ui, width: f32) -> Option<Titles> {
        if !self.expandable {
            return None;
        }
        let width = width - 2. * platform_dp(ui, TITLE_INSET);
        (width > 0.).then(|| self.title_group(ui, width, true))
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
            let mut group = self.title_group(ui, width, false);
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
        if alpha <= 0. || ui.opacity() <= 0. || !ui.is_rect_visible(clip) {
            return;
        }
        let radius = self.title_blur * blur;
        // TopAppBarLayout tests the BlurEffect cutoff after Dp.toPx().
        // The host callback still receives the radius encoded in points.
        let filter = self
            .buttons
            .filter
            .filter(|_| radius * ui.pixels_per_point() > 0.1);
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
}
