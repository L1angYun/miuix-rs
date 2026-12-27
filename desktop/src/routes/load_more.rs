// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from the Apache-2.0 OverscrollLoadMorePage.kt.

use std::{f32::consts::TAU, time::Duration};

use egui::{PointerButton, Rect, Response, Sense, TextureId, Ui, UiBuilder, Vec2, pos2, vec2};
use miuix::{
    Colors, GlassTopAppBar, IconButton, ProgressIndicator, Symbol, TopAppBar,
    geometry::fill_squircle, typography::TextStyles,
};

#[cfg(test)]
mod tests;

const TITLE: &str = "Overscroll + Load More";
const HINT: &str = concat!(
    "Fling to the bottom fast: new items load while the bounce-back plays. ",
    "Fling again — inertial scrolling must keep working."
);
const MARGIN: f32 = 12.;
const PADDING: f32 = 16.;
const FOOTER: f32 = 48.;
const LOAD_DELAY: f64 = 0.8;

#[derive(Default)]
pub(super) struct LoadMore {
    motion: Motion,
    pages: usize,
    near_end: bool,
    deadline: Option<f64>,
}

impl LoadMore {
    fn count(&self) -> usize {
        30 + 20 * self.pages
    }

    pub(super) fn show(&mut self, ui: &mut Ui, show_top: bool, glass: bool, blur: bool) -> bool {
        let now = ui.input(|input| input.time);
        if self.deadline.is_some_and(|deadline| now >= deadline) {
            self.pages += 1;
            self.deadline = None;
        }
        let count = self.count();
        let colors = Colors::of(ui);
        let styles = TextStyles::default();
        // Split-pane mode follows the window, even when this route is only
        // given the narrower detail pane.
        let size = ui.ctx().screen_rect().size();
        let wide = size.x >= 840. || (size.x >= 600. && size.y < 1.2 * size.x);
        let mut bar = GlassTopAppBar::new(TITLE).expandable(!wide);
        let expansion = if show_top && !wide {
            (bar.expanded_height(ui) - 64.).max(0.)
        } else {
            0.
        };
        // The compact classic bar omits the 4-point title bottom padding.
        let inset = if show_top {
            expansion + if wide && !glass { 60. } else { 64. }
        } else {
            0.
        };
        let (view, hit) = ui.allocate_exact_size(ui.available_size(), Sense::drag());
        if !view.is_positive() {
            return false;
        }
        let text_width = (view.width() - 2. * (MARGIN + PADDING)).max(1.);
        let hint = styles
            .body2
            .layout_galley(ui, HINT, colors.on_surface, text_width);
        let summary = colors.on_surface_variant_summary;
        let info = styles.body2.layout_galley(
            ui,
            &format!("Items: {count} · Pages loaded: {}", self.pages),
            summary,
            text_width,
        );
        let card_height = 2. * PADDING + hint.size().y + 8. + info.size().y;
        let first_row = MARGIN + card_height + 8.;
        let row_height = 28. + styles.body1.line_height_points();
        let rows_height = row_height * count as f32;
        let content = inset + first_row + rows_height + MARGIN;
        let height = content + if self.deadline.is_some() { FOOTER } else { 0. };
        self.motion.resize(expansion, first_row);
        self.motion
            .update(ui, &hit, (height - view.height()).max(expansion));
        // LazyColumn has a hint before item 1. Its last three items begin
        // at item 28 on the first page, even if just one pixel is visible.
        // Overscroll translates the layer without changing visible indices.
        if self.deadline.is_none() {
            let end = self.motion.scroll + view.height() - inset;
            let near = end > first_row + (count - 3) as f32 * row_height;
            if near && !self.near_end {
                self.deadline = Some(now + LOAD_DELAY);
            }
            self.near_end = near;
        }
        if let Some(deadline) = self.deadline {
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64(deadline - now));
        }
        let loading = self.deadline.is_some();
        let footer = if loading { FOOTER } else { 0. };
        let painter = ui.painter_at(view);
        let origin = view.left_top()
            + vec2(
                MARGIN,
                inset - self.motion.scroll + self.motion.translation(ui),
            );
        let width = (view.width() - 2. * MARGIN).max(0.);
        let card = Rect::from_min_size(origin + vec2(0., MARGIN), vec2(width, card_height));
        if card.intersects(view) {
            fill_squircle(&painter, card, 16., colors.surface_container);
            let at = card.min + Vec2::splat(PADDING);
            let below = at + vec2(0., hint.size().y + 8.);
            painter.galley(
                at + styles.body2.galley_offset(ui, &hint),
                hint,
                colors.on_surface,
            );
            painter.galley(below + styles.body2.galley_offset(ui, &info), info, summary);
        }
        // A single surface keeps the row seams square. Only measure the
        // visible labels, regardless of how many pages have been appended.
        let rows = Rect::from_min_size(
            origin + vec2(0., first_row),
            vec2(width, rows_height + footer),
        );
        fill_squircle(&painter, rows, 16., colors.surface_container);
        let first = ((view.top() - rows.top()) / row_height).floor() as usize;
        let end = ((view.bottom() - rows.top()) / row_height).ceil() as usize;
        for index in first..end.min(count) {
            let text = styles.body1.layout_galley(
                ui,
                &format!("Item {}", index + 1),
                colors.on_surface,
                text_width,
            );
            let at = rows.min + vec2(PADDING, row_height * index as f32 + 14.);
            painter.galley(
                at + styles.body1.galley_offset(ui, &text),
                text,
                colors.on_surface,
            );
        }
        if loading && rows.bottom() - FOOTER < view.bottom() {
            let text = styles
                .body2
                .layout_galley(ui, "Loading more…", summary, text_width);
            let center = rows.center_bottom() - vec2(0., FOOTER * 0.5);
            let left = center.x - (20. + 8. + text.size().x) * 0.5;
            let icon = Rect::from_min_size(pos2(left, center.y - 10.), Vec2::splat(20.));
            let mut child = ui.new_child(UiBuilder::new().id_salt("loading").max_rect(icon));
            child.shrink_clip_rect(view);
            child.add(ProgressIndicator::indeterminate().circular().width(20.));
            let at = pos2(left + 28., center.y - text.size().y * 0.5);
            painter.galley(at + styles.body2.galley_offset(ui, &text), text, summary);
        }
        if !show_top {
            return false;
        }
        // Paint over the list so the backdrop includes the rows beneath the
        // bar. LazyListState.canScrollBackward excludes the title's travel.
        let mut header = ui.new_child(UiBuilder::new().id_salt("load-more-header").max_rect(view));
        let mut back = false;
        if glass {
            if blur {
                bar = bar
                    .backdrop_texture(TextureId::User(u64::MAX - 1))
                    .progressive_texture(TextureId::User(u64::MAX - 3))
                    .progressive_blur(true)
                    .foreground_filter(crate::gpu::bar_filter);
            }
            bar.scroll_offset(self.motion.scroll)
                .is_content_scrolled(self.motion.scroll > expansion)
                .show(
                    &mut header,
                    |nav| back = nav.icon_button(Symbol::ChevronBackward, "Back").clicked(),
                    |_| {},
                );
        } else {
            let mut classic = TopAppBar::new(TITLE);
            classic = if wide {
                classic.small()
            } else {
                classic.collapsed_fraction(self.motion.scroll / expansion.max(1.))
            };
            if blur {
                classic = classic.backdrop_texture(crate::gpu::NAV_BLUR);
            }
            let (inset, _) = header.allocate_exact_size(
                vec2(view.width(), GlassTopAppBar::MIN_TOP_INSET),
                Sense::hover(),
            );
            header.painter().rect_filled(inset, 0., colors.surface);
            classic.show(
                &mut header,
                |ui| {
                    back = ui
                        .add(
                            IconButton::symbol(Symbol::Back, "Back")
                                .content_color(colors.on_background),
                        )
                        .clicked();
                },
                |_| {},
            );
        }
        back
    }
}

// The list position survives a page insertion independently of the visual
// translation. The latter follows OverscrollFactory.kt and SpringUtils.kt.
#[derive(Default)]
struct Motion {
    scroll: f32,
    expansion: f32,
    first_row: f32,
    snap: Option<(f64, f32)>,
    fling: f32,
    over: f32,
    raw_drag: Option<f32>,
    velocity: f32,
    frequency: f32,
    frame: Option<u64>,
    dragging: bool,
}

impl Motion {
    // Keep the list's first visible item anchored when the hint wraps or a
    // split pane pins the compact bar. Only the expandable title consumes
    // scroll before the list starts moving.
    fn resize(&mut self, expansion: f32, first_row: f32) {
        if self.expansion != expansion || self.first_row != first_row {
            let offset = self.scroll - self.expansion;
            self.scroll = if offset > 0. {
                let reflow = if offset >= self.first_row {
                    first_row - self.first_row
                } else {
                    0.
                };
                expansion + offset + reflow
            } else {
                self.scroll.min(expansion)
            };
            self.expansion = expansion;
            self.first_row = first_row;
            self.snap = None;
        }
    }

    fn stop(&mut self) {
        self.fling = 0.;
        self.over = 0.;
        self.raw_drag = None;
        self.velocity = 0.;
        self.snap = None;
    }

    fn translation(&self, ui: &Ui) -> f32 {
        let density = ui.pixels_per_point();
        (self.over * density).round_ties_even() / density
    }

    // TopAppBar.kt settles a partially collapsed bar after 180 ms of wheel
    // inactivity, or immediately at the end of a drag/fling. The snap uses a
    // critically damped spring with stiffness 2500 and zero initial velocity.
    fn settle_title(&mut self, ui: &Ui, wheel: bool, finished: bool) {
        if self.dragging || self.fling != 0. || self.scroll <= 0. || self.scroll >= self.expansion {
            self.snap = None;
            return;
        }
        let now = ui.input(|i| i.time);
        if wheel || finished {
            let fraction = self.scroll / self.expansion;
            let delay = if wheel { 0.18 } else { 0. };
            self.snap = (0.01..=0.99)
                .contains(&fraction)
                .then_some((now + delay, self.scroll));
        }
        let Some((start, from)) = self.snap else {
            return;
        };
        if now < start {
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64(start - now));
            return;
        }
        let target = if from < self.expansion * 0.5 {
            0.
        } else {
            self.expansion
        };
        let t = 50. * (now - start) as f32;
        self.scroll = target + (from - target) * (1. + t) * (-t).exp();
        if (self.scroll - target).abs() * ui.pixels_per_point() < 0.01 {
            self.scroll = target;
            self.snap = None;
        } else {
            ui.ctx().request_repaint();
        }
    }

    fn shift(&mut self, mut delta: f32, max: f32, range: f32) {
        // Invert damping only when taking over a running rebound. Near full
        // stretch several distinct finger positions share one f32 offset.
        let mut raw = self.raw_drag.unwrap_or_else(|| {
            let t = (1. - 3. * f64::from(self.over.abs()) / f64::from(range)).max(0.);
            self.over.signum() * range * (1. - t.cbrt()) as f32
        });
        if delta * raw < 0. {
            let undo = delta.signum() * delta.abs().min(raw.abs());
            raw += undo;
            delta -= undo;
        }
        let next = (self.scroll - delta).clamp(0., max);
        let used = self.scroll - next;
        self.scroll = next;
        // The content can grow during a rebound. A fresh drag into the
        // appended rows must unwind stale overscroll, not get stuck there.
        if used * raw > 0. {
            raw -= used.signum() * used.abs().min(raw.abs());
        }
        raw = (raw + (delta - used)).clamp(-range, range);
        self.raw_drag = Some(raw);
        let x = f64::from(raw.abs() / range);
        self.over = raw.signum() * (f64::from(range) * (x - x * x + x * x * x / 3.)) as f32;
    }

    fn rebound(&mut self, velocity: f32, density: f32) {
        self.velocity = velocity;
        self.frequency = TAU
            / if velocity.abs() * density > 5000. {
                0.55
            } else {
                0.40
            };
    }

    fn update(&mut self, ui: &Ui, hit: &Response, max: f32) {
        self.scroll = self.scroll.clamp(0., max);
        let frame = ui.ctx().cumulative_frame_nr();
        if self.frame == Some(frame) {
            return;
        }
        self.frame = Some(frame);
        let density = ui.pixels_per_point();
        let range = ui.ctx().screen_rect().height().max(1.);
        let animate = ui.style().animation_time > 0.;
        let (dt, cancelled, velocity) = ui.input(|input| {
            (
                input.stable_dt.min(0.1),
                !input.focused
                    || input.events.iter().any(|event| {
                        matches!(
                            event,
                            egui::Event::Touch {
                                phase: egui::TouchPhase::Cancel,
                                ..
                            } | egui::Event::WindowFocused(false)
                        )
                    }),
                input.pointer.velocity().y,
            )
        });
        if cancelled || !hit.enabled() {
            self.dragging = false;
            self.stop();
            return;
        }
        let released = self.dragging && hit.drag_stopped_by(PointerButton::Primary);
        let was_flinging = self.fling != 0.;
        let drag = hit.dragged_by(PointerButton::Primary) && (self.dragging || hit.drag_started());
        self.dragging = drag;
        let wheel = if !drag && ui.rect_contains_pointer(hit.rect) {
            ui.input_mut(|input| std::mem::take(&mut input.smooth_scroll_delta.y))
        } else {
            0.
        };
        let scale = ui
            .ctx()
            .layer_transform_from_global(hit.layer_id)
            .map_or(1., |transform| transform.scaling);
        if released {
            // Response::drag_delta() is zero on pointer-up, even when the
            // event batch includes the contact's last movement.
            let delta = ui.input(|input| input.pointer.delta().y) * scale;
            if delta.is_finite() && delta != 0. {
                self.shift(delta, max, range);
            }
        }
        if drag || wheel != 0. {
            self.fling = 0.;
            let delta = if !drag {
                wheel
            } else if hit.drag_started() {
                // The previous cursor may be a different finger. Only use
                // movement after this contact's down event on its first frame.
                let origin = ui.input(|i| i.pointer.press_origin());
                let local = ui.ctx().layer_transform_from_global(hit.layer_id);
                hit.interact_pointer_pos()
                    .zip(origin)
                    .map_or(0., |(pos, at)| {
                        pos.y - local.map_or(at, |transform| transform * at).y
                    })
            } else {
                hit.drag_delta().y
            };
            if delta != 0. && delta.is_finite() {
                self.shift(delta, max, range);
            }
            self.rebound(0., density);
        } else if animate {
            if released {
                let velocity = velocity * scale;
                self.fling = velocity;
                if self.over.abs() * density > 1. {
                    self.rebound(velocity, density);
                    self.fling = if velocity * self.over > 0. {
                        0.
                    } else {
                        velocity / 2.13333
                    };
                }
            }
            // Match egui's kinetic friction until a boundary takes the
            // residual velocity; keep the spring alive as the list grows.
            let speed = (self.fling.abs() - 1000. * dt).max(0.);
            self.fling = if speed < 20. {
                0.
            } else {
                self.fling.signum() * speed
            };
            let next = self.scroll - self.fling * dt;
            self.scroll = next.clamp(0., max);
            if self.scroll != next {
                self.rebound(self.fling / 1.53333, density);
                self.fling = 0.;
            }
            if self.over != 0. || self.velocity != 0. {
                self.raw_drag = None;
                let dt = dt.clamp(0.001, 0.016);
                let omega = self.frequency;
                self.velocity -= (2. * omega * self.velocity + omega * omega * self.over) * dt;
                let next = self.over + self.velocity * dt;
                if next * self.over < 0. || next.abs() * density < 1. {
                    self.over = 0.;
                    self.velocity = 0.;
                } else {
                    self.over = next;
                }
            }
        }
        if !animate {
            self.stop();
        } else {
            self.settle_title(ui, wheel != 0., released || was_flinging);
            if self.fling != 0. || (!drag && self.over != 0.) {
                ui.ctx().request_repaint();
            }
        }
    }
}
