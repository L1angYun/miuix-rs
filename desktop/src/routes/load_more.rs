// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from the Apache-2.0 OverscrollLoadMorePage.kt.

use std::{f32::consts::TAU, time::Duration};

use egui::{FontId, PointerButton, Rect, Response, Sense, Ui, UiBuilder, Vec2, pos2, vec2};
use miuix::{
    Colors, IconButton, Palette, ProgressIndicator, Symbol, TopAppBar, VerticalScrollAdapter,
    VerticalScrollBar, geometry::fill_squircle, typography::TextStyles,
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

    pub(super) fn show(&mut self, ui: &mut Ui, show_top: bool) -> bool {
        let now = ui.input(|input| input.time);
        if self.deadline.is_some_and(|deadline| now >= deadline) {
            self.pages += 1;
            self.deadline = None;
        }
        let count = self.count();
        let colors = Colors::of(ui);
        let styles = TextStyles::default();
        let size = ui.available_size();
        let wide = size.x >= 840. || (size.x >= 600. && size.y < 1.2 * size.x);
        // Reserve the title's actual wrapped height. A drag first collapses
        // the header, and the remainder moves the list, never both at once.
        let expansion = if show_top && !wide {
            ui.painter()
                .layout(
                    TITLE.into(),
                    FontId::proportional(32.),
                    colors.on_surface,
                    (size.x - 52.).max(1.),
                )
                .size()
                .y
        } else {
            0.
        };
        let collapsed = self.motion.scroll.min(expansion);
        let mut back = false;
        if show_top {
            let bar = TopAppBar::new(TITLE);
            let bar = if wide {
                bar.small()
            } else {
                bar.collapsed_fraction(collapsed / expansion.max(1.))
            };
            bar.show(
                ui,
                |ui| {
                    let hit = ui.add(IconButton::new("", "Back"));
                    Symbol::Back.paint(
                        ui.painter(),
                        Rect::from_center_size(hit.rect.center(), Vec2::splat(24.)),
                        Palette::of(ui).on_background,
                    );
                    back = hit.clicked();
                },
                |_| {},
            );
        }
        let (view, hit) = ui.allocate_exact_size(ui.available_size(), Sense::drag());
        if !view.is_positive() {
            return back;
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
        let content = collapsed + first_row + rows_height + MARGIN;
        let height = content + if self.deadline.is_some() { FOOTER } else { 0. };
        self.motion
            .update(ui, &hit, (height - view.height()).max(0.));
        // LazyColumn has a hint before item 1. Its last three items begin
        // at item 28 on the first page, even if just one pixel is visible.
        // Overscroll translates the layer without changing visible indices.
        if self.deadline.is_none() {
            let end = self.motion.scroll + view.height() - collapsed;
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
        if self.motion.scroll.min(expansion) != collapsed {
            ui.ctx().request_repaint();
        }
        let loading = self.deadline.is_some();
        let footer = if loading { FOOTER } else { 0. };
        let painter = ui.painter_at(view);
        let origin = view.left_top()
            + vec2(
                MARGIN,
                collapsed - self.motion.scroll + self.motion.translation(ui),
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
        let mut adapter =
            VerticalScrollAdapter::new(&mut self.motion.scroll, content + footer, view.height());
        if VerticalScrollBar::new()
            .attach_adapter(ui, hit.id, view, &mut adapter)
            .is_some_and(|bar| bar.changed())
        {
            self.motion.stop();
            ui.ctx().request_repaint();
        }
        back
    }
}

// The list position survives a page insertion independently of the visual
// translation. The latter follows OverscrollFactory.kt and SpringUtils.kt.
#[derive(Default)]
struct Motion {
    scroll: f32,
    fling: f32,
    over: f32,
    velocity: f32,
    frequency: f32,
    frame: Option<u64>,
    dragging: bool,
}

impl Motion {
    fn stop(&mut self) {
        self.fling = 0.;
        self.over = 0.;
        self.velocity = 0.;
    }

    fn translation(&self, ui: &Ui) -> f32 {
        let density = ui.pixels_per_point();
        (self.over * density).round() / density
    }

    fn shift(&mut self, mut delta: f32, max: f32, range: f32) {
        // Invert the damping curve to take over a running rebound. Reverse
        // motion first removes stretch before scrolling back into the list.
        let mut raw =
            self.over.signum() * range * (1. - (1. - 3. * self.over.abs() / range).max(0.).cbrt());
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
        raw += delta - used;
        let x = (raw.abs() / range).min(1.);
        self.over = raw.signum() * range * (x - x * x + x * x * x / 3.);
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
        let drag = hit.dragged_by(PointerButton::Primary) && (self.dragging || hit.drag_started());
        self.dragging = drag;
        let wheel = if !drag && ui.rect_contains_pointer(hit.rect) {
            ui.input_mut(|input| std::mem::take(&mut input.smooth_scroll_delta.y))
        } else {
            0.
        };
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
        } else if self.fling != 0. || (!drag && self.over != 0.) {
            ui.ctx().request_repaint();
        }
    }
}
