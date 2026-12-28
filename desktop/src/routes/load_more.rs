// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from the Apache-2.0 OverscrollLoadMorePage.kt.

use std::{f32::consts::TAU, fmt::Write, time::Duration};

use egui::{PointerButton, Rect, Response, Sense, Ui, UiBuilder, Vec2, pos2, vec2};
use miuix::{
    Colors, GlassTopAppBar, IconButton, InfiniteProgressIndicator, Symbol, TopAppBar,
    geometry::fill_squircle,
    typography::{TextStyles, paint_galley, platform_dp},
};

#[cfg(test)]
use egui::TextureId;
#[cfg(test)]
mod tests;

const TITLE: &str = "Overscroll + Load More";
const HINT: &str = concat!(
    "Fling to the bottom fast: new items load while the bounce-back plays. ",
    "Fling again — inertial scrolling must keep working."
);
const LOAD_DELAY: f64 = 0.8;

#[derive(Default)]
pub(super) struct LoadMore {
    motion: Motion,
    pages: usize,
    near_end: bool,
    deadline: Option<f64>,
    label: String,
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
        let styles = TextStyles::of(ui);
        // Split-pane mode follows the window, even when this route is only
        // given the narrower detail pane.
        let size = ui.ctx().screen_rect().size();
        let wide = size.x >= 840. || (size.x >= 600. && size.y < 1.2 * size.x);
        let bar = GlassTopAppBar::new(TITLE).expandable(!wide);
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
        let margin = platform_dp(ui, 12.);
        let padding = platform_dp(ui, 16.);
        let gap = platform_dp(ui, 8.);
        let width = (view.width() - 2. * margin).max(0.);
        let text_width = (width - 2. * padding).max(1.);
        let hint = styles
            .body2
            .layout_galley(ui, HINT, colors.on_surface, text_width);
        let summary = colors.on_surface_variant_summary;
        self.label.clear();
        write!(self.label, "Items: {count} · Pages loaded: {}", self.pages).unwrap();
        let info = styles
            .body2
            .layout_galley(ui, &self.label, summary, text_width);
        let hint_height = platform_dp(ui, hint.size().y);
        let card_height = 2. * padding + hint_height + gap + platform_dp(ui, info.size().y);
        let first_row = margin + card_height + gap;
        // LazyColumn measures each side of the 14 dp padding separately.
        // Use the same line box as the painted labels, including native metrics.
        let row_padding = platform_dp(ui, 14.);
        let row_height = 2. * row_padding + platform_dp(ui, styles.body1.line_height_for(ui));
        let rows_height = row_height * count as f32;
        let icon_size = platform_dp(ui, 20.);
        let measure_footer = || {
            let text = styles.body2.layout_galley(
                ui,
                "Loading more…",
                summary,
                (width - icon_size - gap).max(1.),
            );
            let height = 2. * row_padding + icon_size.max(platform_dp(ui, text.size().y));
            (height, text)
        };
        let mut footer = self.deadline.map(|_| measure_footer());
        let height = inset + first_row + rows_height + margin + footer.as_ref().map_or(0., |f| f.0);
        self.motion.resize(expansion, first_row, row_height);
        self.motion
            .update(ui, &hit, (height - view.height()).max(expansion));
        // LazyColumn has a hint before item 1. Its last three items begin
        // at item 28 on the first page, even if just one pixel is visible.
        // Overscroll translates the layer without changing visible indices.
        if self.deadline.is_none() {
            let end = platform_dp(ui, self.motion.scroll + view.height() - inset);
            let near = end > platform_dp(ui, first_row + (count - 3) as f32 * row_height);
            if near && !self.near_end {
                self.deadline = Some(now + LOAD_DELAY);
                footer = Some(measure_footer());
            }
            self.near_end = near;
        }
        if let Some(deadline) = self.deadline {
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64(deadline - now));
        }
        // The factory clips the translated layer to its own viewport. A
        // rebound after appending rows must not reveal unmeasured content
        // below the previous bottom or wake an offscreen spinner.
        let shift = self.motion.translation(ui);
        let clip = view
            .intersect(view.translate(vec2(0., shift)))
            .intersect(ui.clip_rect());
        let painter = ui.painter_at(clip);
        let origin =
            view.left_top() + vec2(margin, platform_dp(ui, inset - self.motion.scroll) + shift);
        let card = Rect::from_min_size(origin + vec2(0., margin), vec2(width, card_height));
        if card.intersects(clip) {
            fill_squircle(&painter, card, 16., colors.surface_container);
            let at = card.min + Vec2::splat(padding);
            let below = at + vec2(0., hint_height + gap);
            paint_galley(
                &painter,
                at + styles.body2.galley_offset(ui, &hint),
                hint,
                colors.on_surface,
            );
            paint_galley(
                &painter,
                below + styles.body2.galley_offset(ui, &info),
                info,
                summary,
            );
        }
        // A single surface keeps the row seams square. Only measure the
        // visible labels, regardless of how many pages have been appended.
        let rows = Rect::from_min_size(
            origin + vec2(0., first_row),
            vec2(width, rows_height + footer.as_ref().map_or(0., |f| f.0)),
        );
        if rows.intersects(clip) {
            fill_squircle(&painter, rows, 16., colors.surface_container);
        }
        let first = ((clip.top() - rows.top()) / row_height).floor() as usize;
        let end = ((clip.bottom() - rows.top()) / row_height).ceil() as usize;
        for index in first..end.min(count) {
            self.label.clear();
            write!(self.label, "Item {}", index + 1).unwrap();
            let text = styles
                .body1
                .layout_galley(ui, &self.label, colors.on_surface, text_width);
            let at = rows.min + vec2(padding, row_height * index as f32 + row_padding);
            paint_galley(
                &painter,
                at + styles.body1.galley_offset(ui, &text),
                text,
                colors.on_surface,
            );
        }
        if let Some((footer, footer_text)) = footer
            && rows.bottom() - footer < clip.bottom()
            && rows.bottom() > clip.top()
        {
            let top = rows.bottom() - footer;
            let left = rows.left()
                + platform_dp(ui, (width - icon_size - gap - footer_text.size().x) * 0.5);
            let icon = Rect::from_min_size(
                pos2(left, top + platform_dp(ui, (footer - icon_size) * 0.5)),
                Vec2::splat(icon_size),
            );
            if icon.intersects(clip) {
                let mut child = ui.new_child(UiBuilder::new().id_salt("loading").max_rect(icon));
                child.shrink_clip_rect(clip);
                child.add(InfiniteProgressIndicator::new().size(icon_size));
            }
            let at = pos2(
                icon.right() + gap,
                top + platform_dp(ui, (footer - footer_text.size().y) * 0.5),
            );
            paint_galley(
                &painter,
                at + styles.body2.galley_offset(ui, &footer_text),
                footer_text,
                summary,
            );
        }
        if !show_top {
            return false;
        }
        // Paint over the list so the backdrop includes the rows beneath the
        // bar. LazyListState.canScrollBackward excludes the title's travel.
        let mut header = ui.new_child(UiBuilder::new().id_salt("load-more-header").max_rect(view));
        let mut back = false;
        if glass {
            super::header::glass_material(bar, blur)
                .scroll_offset(self.motion.scroll)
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

// egui retains interact_pos on a touch-up followed by PointerGone, but its
// frame delta is then zero and the velocity history excludes that sample.
// Keep the last segment of the owned contact in global coordinates.
struct Contact {
    y: f32,
    time: f64,
    recent: Option<(f64, f32)>,
}

impl Contact {
    fn sample(&mut self, y: f32, now: f64) {
        let delta = y - self.y;
        let dt = now - self.time;
        if delta != 0. {
            self.recent = if dt > 0.001 && dt <= 0.1 {
                Some((now, delta / dt as f32))
            } else {
                None
            };
        }
        self.y = y;
        self.time = now;
    }

    fn velocity(&self, average: f32) -> f32 {
        // Prefer egui's smoothed velocity except for a fast two-sample
        // gesture or a reversal still masked by its 100 ms history.
        match self.recent {
            Some((at, _)) if self.time - at > 0.1 => 0.,
            Some((_, last)) if last * average <= 0. => last,
            _ => average,
        }
    }
}

// The list position survives a page insertion independently of the visual
// translation. The latter follows OverscrollFactory.kt and SpringUtils.kt.
#[derive(Default)]
struct Motion {
    scroll: f32,
    expansion: f32,
    first_row: f32,
    row_height: f32,
    snap: Option<(f64, f32)>,
    fling: f32,
    over: f32,
    raw_drag: Option<f32>,
    velocity: f32,
    frequency: f32,
    frame: Option<u64>,
    contact: Option<Contact>,
}

impl Motion {
    // Keep the list's first visible item anchored when the hint wraps or a
    // split pane pins the compact bar. Only the expandable title consumes
    // scroll before the list starts moving.
    fn resize(&mut self, expansion: f32, first_row: f32, row_height: f32) {
        if self.expansion != expansion
            || self.first_row != first_row
            || self.row_height != row_height
        {
            let offset = self.scroll - self.expansion;
            self.scroll = if offset > 0. {
                let reflow = if offset >= self.first_row && self.row_height > 0. {
                    // LazyListState retains the row key and in-row offset
                    // when changing font metrics or moving between displays.
                    let preceding = ((offset - self.first_row) / self.row_height).floor();
                    first_row - self.first_row + preceding * (row_height - self.row_height)
                } else {
                    0.
                };
                expansion + offset + reflow
            } else {
                self.scroll.min(expansion)
            };
            self.expansion = expansion;
            self.first_row = first_row;
            self.row_height = row_height;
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
        if self.contact.is_some()
            || self.fling != 0.
            || self.scroll <= 0.
            || self.scroll >= self.expansion
        {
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
        let requested = self.scroll - delta;
        let next = requested.clamp(0., max);
        let used = self.scroll - next;
        self.scroll = next;
        // The content can grow during a rebound. A fresh drag into the
        // appended rows must unwind stale overscroll, not get stuck there.
        if used * raw > 0. {
            raw -= used.signum() * used.abs().min(raw.abs());
        }
        // No fractional residual from subtracting two large scroll offsets
        // when the entire movement was consumed inside the list.
        raw = (raw + (next - requested)).clamp(-range, range);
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

    fn release(&mut self, velocity: f32, density: f32) {
        self.raw_drag = None;
        self.fling = velocity;
        if self.over.abs() * density > 1. {
            self.rebound(velocity, density);
            // OverscrollFactory.applyToFling passes the attenuated inward
            // velocity directly to the list. Outward velocity stays here.
            self.fling = if velocity * self.over > 0. {
                0.
            } else {
                velocity / 2.13333
            };
        } else {
            self.over = 0.;
            self.velocity = 0.;
        }
    }

    fn advance(&mut self, dt: f32, max: f32, density: f32) {
        // Match egui's kinetic friction until a boundary takes the residual
        // velocity. Start each spring with the current, unmoved sample.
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
        } else if self.over != 0. || self.velocity != 0. {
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
        let released = self.contact.is_some() && hit.drag_stopped_by(PointerButton::Primary);
        let (now, dt, cancelled, position, velocity) = ui.input(|input| {
            (
                input.time,
                input.stable_dt.clamp(0., 0.1),
                !input.focused
                    || input.events.iter().any(|event| {
                        matches!(
                            event,
                            egui::Event::Touch {
                                phase: egui::TouchPhase::Cancel,
                                ..
                            } | egui::Event::WindowFocused(false)
                        ) || (self.contact.is_some()
                            && !released
                            && matches!(event, egui::Event::PointerGone))
                    }),
                input
                    .pointer
                    .interact_pos()
                    .map(|p| p.y)
                    .filter(|y| y.is_finite()),
                input.pointer.velocity().y,
            )
        });
        let held = hit.dragged_by(PointerButton::Primary);
        if cancelled
            || !hit.enabled()
            || (self.contact.is_some() && ((!held && !released) || position.is_none()))
        {
            self.contact = None;
            self.stop();
            return;
        }
        let was_flinging = self.fling != 0.;
        let started = held && hit.drag_started();
        if started {
            self.contact = ui
                .input(|input| input.pointer.press_origin())
                .map(|origin| Contact {
                    y: origin.y,
                    time: now,
                    recent: None,
                });
        }
        let mut release_velocity = 0.;
        if let Some(mut contact) = self.contact.take() {
            let scale = ui
                .ctx()
                .layer_transform_from_global(hit.layer_id)
                .map_or(1., |t| t.scaling);
            // A frame may contain moves on both sides of a press or lift.
            // Apply each owned delta in order, but take a single velocity
            // sample because egui gives the entire batch one timestamp.
            let mut y = contact.y;
            ui.input(|input| {
                let mut active = !started || !input.pointer.primary_pressed();
                for event in &input.events {
                    let (next, up) = match *event {
                        egui::Event::PointerButton {
                            button: PointerButton::Primary,
                            pressed: true,
                            ..
                        } => {
                            active = true;
                            continue;
                        }
                        egui::Event::PointerButton {
                            button: PointerButton::Primary,
                            pressed: false,
                            pos,
                            ..
                        } if active => (pos.y, true),
                        egui::Event::PointerMoved(pos) if active => (pos.y, false),
                        _ => continue,
                    };
                    let delta = (next - y) * scale;
                    if delta.is_finite() && delta != 0. {
                        self.shift(delta, max, range);
                        y = next;
                    }
                    if up {
                        break;
                    }
                }
            });
            contact.sample(y, now);
            if released {
                // PointerState includes hover events after UP. Their
                // displacement cannot contribute to the list's fling.
                let average = if position == Some(y) { velocity } else { 0. };
                release_velocity = contact.velocity(average) * scale;
            } else {
                self.contact = Some(contact);
            }
        }
        let drag = self.contact.is_some();
        let wheel = if !drag && !released && ui.rect_contains_pointer(hit.rect) {
            ui.input_mut(|input| std::mem::take(&mut input.smooth_scroll_delta.y))
        } else {
            0.
        };
        if drag || wheel != 0. {
            self.fling = 0.;
            if wheel != 0. && wheel.is_finite() {
                self.shift(wheel, max, range);
            }
            self.rebound(0., density);
        } else if animate {
            if released {
                self.release(release_velocity, density);
            } else if self.fling != 0. || self.over != 0. || self.velocity != 0. {
                self.advance(dt, max, density);
            }
        }
        if !animate {
            self.stop();
        } else {
            self.settle_title(ui, wheel != 0., released || was_flinging);
            if !drag && (self.fling != 0. || self.over != 0. || self.velocity != 0.) {
                ui.ctx().request_repaint();
            }
        }
    }
}
