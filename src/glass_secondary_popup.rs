// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Apache-2.0 GlassSecondaryPopup.kt and GlassPopupSurface.kt.

//! A secondary glass panel that grows from a row in a primary menu.
//!
//! Save the row's screen-space bounds when it is activated. Keep the primary
//! menu mounted in its stacked state while the secondary menu is open. Use a
//! distinct, stable salt for each submenu. Call the secondary panel after the
//! primary one, including during dismissal.
//!
//! ```
//! # fn submenu(ctx: &egui::Context, open: &mut bool, row: egui::Rect) {
//! use miuix::GlassSecondaryPopup;
//! GlassSecondaryPopup::new("sort-options", row)
//!     .width(row.width())
//!     .show(ctx, open, |ui| {
//!         if ui.button("Back").clicked() { ui.close(); }
//!         ui.separator();
//!         ui.label("Sort options");
//!     });
//! # }
//! ```

use crate::{
    GlassSurface, Palette, VerticalScrollBar, glass_popup::spring, menus::block_popup_background,
};
use egui::{
    Area, Context, Event, Frame, Id, InnerResponse, Key, LayerId, Margin, Modifiers, Order,
    PointerButton, Rect, ScrollArea, Sense, Shape, TouchPhase, Ui, Vec2, epaint::ClippedShape,
    layers::ShapeIdx, pos2, scroll_area::ScrollBarVisibility, vec2,
};
use std::{hash::Hash, sync::Arc};

#[cfg(test)]
mod tests;

/// Align the panel to its row's start edge and shift it into the safe area.
/// A submenu near the bottom slides upward without flipping above its anchor.
pub fn place_glass_secondary_popup(
    anchor: Rect,
    size: Vec2,
    margin: f32,
    window: Rect,
    rtl: bool,
) -> Rect {
    let margin = margin.max(0.);
    let size = size
        .min(window.size() - Vec2::splat(2. * margin))
        .max(Vec2::ZERO);
    let start = if rtl {
        anchor.right() - size.x
    } else {
        anchor.left()
    };
    let min = window.min + Vec2::splat(margin);
    let max = (window.max - Vec2::splat(margin) - size).max(min);
    Rect::from_min_size(
        pos2(start.clamp(min.x, max.x), anchor.top().clamp(min.y, max.y)),
        size,
    )
}

/// Interpolated clip. Padding around the first row is visible even at zero.
pub fn secondary_popup_rect(anchor: Rect, end: Rect, top: f32, bottom: f32, fraction: f32) -> Rect {
    let t = fraction.clamp(0., 1.);
    Rect::from_min_max(
        (anchor.min - vec2(0., top)).lerp(end.min, t),
        (anchor.max + vec2(0., bottom)).lerp(end.max, t),
    )
}

#[derive(Default, Clone)]
struct Motion {
    last: Option<f64>,
    open: bool,
    progress: f32,
    velocity: f32,
    back: f32,
    back_velocity: f32,
}

impl Motion {
    fn update(&mut self, now: f64, open: bool, back: f32, animate: bool) {
        let mut dt = (now - self.last.replace(now).unwrap_or(now)).clamp(0., 1.) as f32;
        if self.open != open {
            self.open = open;
            dt = 0.;
        }
        let goal = f32::from(open);
        if !animate {
            self.progress = goal;
            self.velocity = 0.;
            self.back = back;
            self.back_velocity = 0.;
            return;
        }
        let response = if open { 0.35 } else { 0.2 };
        spring(
            &mut self.progress,
            &mut self.velocity,
            dt,
            goal,
            0.95,
            response,
        );
        if back > 0. {
            self.back = back;
            self.back_velocity = 0.;
        } else if open {
            // A cancelled back gesture returns smoothly to the expanded panel.
            spring(&mut self.back, &mut self.back_velocity, dt, 0., 0.95, 0.35);
        }
    }

    fn fraction(&self) -> f32 {
        self.progress * (1. - self.back.clamp(0., 1.))
    }
}

#[derive(Clone)]
struct Picture {
    origin: egui::Pos2,
    settled: Rect,
    rows: Arc<[ClippedShape]>,
    palette: Palette,
    scroll: Id,
}

#[derive(Default, Clone)]
struct State {
    motion: Motion,
    picture: Option<Picture>,
    anchor: Option<Rect>,
    frame: Option<Rect>,
    previous_focus: Option<Id>,
    outside: bool,
}

impl State {
    // The primary pointer owns an outside gesture from its first down until
    // release. A cancelled touch must not be mistaken for a dismissal.
    fn outside_release(&mut self, events: &[Event], host: Rect) -> bool {
        if events.iter().any(|e| {
            matches!(
                e,
                Event::Touch {
                    phase: TouchPhase::Cancel,
                    ..
                } | Event::WindowFocused(false)
            )
        }) {
            self.outside = false;
            return false;
        }
        for event in events {
            match *event {
                Event::PointerButton {
                    pos,
                    pressed: true,
                    button: PointerButton::Primary,
                    ..
                } => {
                    self.outside =
                        host.contains(pos) && self.frame.is_some_and(|r| !r.contains(pos));
                }
                Event::PointerButton {
                    pressed: false,
                    button: PointerButton::Primary,
                    ..
                } if std::mem::take(&mut self.outside) => return true,
                Event::PointerGone => self.outside = false,
                _ => {}
            }
        }
        false
    }
}

/// A caller-controlled submenu with an independent interaction layer.
///
/// The caller owns the open flag. A back key, an outside release or
/// `ui.close()` clears that flag without closing the primary egui popup.
#[must_use = "Call show every frame, including during the collapse animation"]
pub struct GlassSecondaryPopup<'a> {
    id: Id,
    anchor: Rect,
    surface: GlassSurface,
    width: f32,
    max_height: f32,
    safe_margin: f32,
    bounds: Option<Rect>,
    rtl: bool,
    radius: f32,
    padding: Margin,
    back: f32,
    dismiss: Option<Box<dyn FnOnce() + 'a>>,
    finished: Option<Box<dyn FnOnce() + 'a>>,
}

impl<'a> GlassSecondaryPopup<'a> {
    /// The anchor is the clicked primary row in global, logical coordinates.
    pub fn new(id_salt: impl Hash, anchor_bounds: Rect) -> Self {
        Self {
            id: Id::new(("miuix.glass.secondary", id_salt)),
            anchor: anchor_bounds,
            surface: GlassSurface::new(),
            width: anchor_bounds.width().clamp(200., 288.),
            max_height: 416.,
            safe_margin: 12.,
            bounds: None,
            rtl: false,
            radius: 24.,
            padding: Margin::symmetric(0, 8),
            back: 0.,
            dismiss: None,
            finished: None,
        }
    }

    /// Reuse the primary menu's material. A backdrop may include the primary
    /// menu but must exclude the secondary panel itself.
    pub fn surface(mut self, surface: GlassSurface) -> Self {
        self.surface = surface;
        self
    }

    pub fn backdrop_texture(mut self, texture: egui::TextureId) -> Self {
        self.surface = self.surface.backdrop_texture(texture);
        self
    }

    /// Use the primary panel's measured width, subject to the host bounds.
    pub fn width(mut self, width: f32) -> Self {
        if width.is_finite() {
            self.width = width.max(1.);
        }
        self
    }

    pub fn max_height(mut self, height: f32) -> Self {
        if height.is_finite() {
            self.max_height = height.max(1.);
        }
        self
    }

    pub fn safe_margin(mut self, margin: f32) -> Self {
        if margin.is_finite() {
            self.safe_margin = margin.max(0.);
        }
        self
    }

    /// Intersect placement and outside interaction with a smaller host.
    pub fn window_bounds(mut self, bounds: Rect) -> Self {
        self.bounds = Some(bounds);
        self
    }

    pub fn right_to_left(mut self, rtl: bool) -> Self {
        self.rtl = rtl;
        self
    }

    pub fn corner_radius(mut self, radius: f32) -> Self {
        if radius.is_finite() {
            self.radius = radius.max(0.);
        }
        self
    }

    pub fn padding(mut self, padding: Margin) -> Self {
        self.padding = padding;
        self
    }

    /// Preview predictive back. Reset to zero to cancel, or clear the open
    /// flag to commit the gesture and continue closing from that fraction.
    pub fn back_progress(mut self, progress: f32) -> Self {
        if progress.is_finite() {
            self.back = progress.clamp(0., 1.);
        }
        self
    }

    pub fn on_dismiss_request(mut self, callback: impl FnOnce() + 'a) -> Self {
        self.dismiss = Some(Box::new(callback));
        self
    }

    pub fn on_dismiss_finished(mut self, callback: impl FnOnce() + 'a) -> Self {
        self.finished = Some(Box::new(callback));
        self
    }

    fn clip(&self, anchor: Rect, end: Rect, progress: f32) -> Rect {
        secondary_popup_rect(
            anchor,
            end,
            f32::from(self.padding.top),
            f32::from(self.padding.bottom),
            progress,
        )
    }

    /// Return live content while open. During dismissal only a retained display
    /// list is replayed, so the parent can immediately accept the next press.
    pub fn show<R>(
        mut self,
        ctx: &Context,
        open: &mut bool,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> Option<InnerResponse<R>> {
        let key = self.id.with("state");
        let mut state = ctx
            .data_mut(|d| d.remove_temp::<State>(key))
            .unwrap_or_default();
        let screen = ctx.screen_rect();
        let host = self
            .bounds
            .map_or(screen, |bounds| screen.intersect(bounds));
        let allowed = host.is_positive() && host.size().min_elem() > self.safe_margin * 2.;
        let opening = *open && !state.motion.open;
        if opening && (!allowed || !self.anchor.is_finite() || !self.anchor.is_positive()) {
            *open = false;
        } else if opening {
            state.anchor = Some(self.anchor);
            state.outside = false;
            state.previous_focus = ctx.memory(|m| m.focused());
        }
        let anchor = state.anchor?;
        let layer = LayerId::new(Order::Foreground, self.id);
        let was_open = state.motion.open;
        let mut requested = false;
        if *open && was_open {
            requested = ctx.input_mut(|i| {
                i.consume_key(Modifiers::NONE, Key::Escape)
                    || i.consume_key(Modifiers::NONE, Key::BrowserBack)
                    || state.outside_release(&i.events, host)
            });
        }
        if requested || !allowed {
            *open = false;
        }
        let now = ctx.input(|i| i.time);
        let animate = ctx.style().animation_time > 0.;
        state.motion.update(now, *open, self.back, animate);
        let mut output = None;
        if *open {
            let result = self.layout(ctx, layer, host, anchor, &mut state, content);
            if result.response.should_close() {
                *open = false;
                requested = true;
                state.motion.update(now, false, self.back, animate);
                ctx.request_discard("Release secondary popup targets");
            }
            output = Some(result);
        }
        if !*open && (was_open || requested) {
            state.outside = false;
            if let Some(focused) = ctx.memory(|m| m.focused())
                && ctx
                    .read_response(focused)
                    .is_some_and(|r| r.layer_id == layer)
            {
                ctx.memory_mut(|m| m.surrender_focus(focused));
            }
            if requested {
                if let Some(previous) = state.previous_focus.take() {
                    ctx.memory_mut(|m| m.request_focus(previous));
                }
                if let Some(callback) = self.dismiss.take() {
                    callback();
                }
            }
        }
        if !*open && state.motion.progress == 0. {
            if let Some(picture) = state.picture {
                ctx.data_mut(|d| d.remove::<egui::scroll_area::State>(picture.scroll));
            }
            if let Some(callback) = self.finished {
                callback();
            }
            return output;
        }
        if let Some(picture) = &state.picture {
            let clip = self.clip(anchor, picture.settled, state.motion.fraction());
            state.frame = Some(clip);
            picture.paint(
                ctx,
                layer,
                host,
                clip,
                self.surface.corner_radius(self.radius),
            );
        }
        if state.motion.progress != f32::from(*open)
            || state.motion.velocity != 0.
            || (*open && (state.motion.back != self.back || state.motion.back_velocity != 0.))
        {
            ctx.request_repaint();
        }
        ctx.data_mut(|d| d.insert_temp(key, state));
        output
    }

    fn layout<R>(
        &self,
        ctx: &Context,
        layer: LayerId,
        host: Rect,
        anchor: Rect,
        state: &mut State,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        let available = host.size() - Vec2::splat(self.safe_margin * 2.);
        let size = vec2(self.width, self.max_height).min(available);
        let height = state
            .picture
            .as_ref()
            .map_or(size.y, |p| p.settled.height().min(size.y));
        let place = |height| {
            place_glass_secondary_popup(
                anchor,
                vec2(size.x, height),
                self.safe_margin,
                host,
                self.rtl,
            )
        };
        let frame = self.clip(anchor, place(height), state.motion.fraction());
        let start = ctx.graphics_mut(|g| g.entry(layer).next_idx().0);
        let mut area = Area::new(self.id)
            .order(Order::Foreground)
            .movable(false)
            .sense(Sense::hover())
            .constrain(false)
            .fade_in(false)
            .default_size(size)
            .fixed_pos(frame.min)
            .show(ctx, |ui| {
                ui.set_clip_rect(host);
                block_popup_background(ui, self.id);
                ui.set_clip_rect(frame.intersect(host));
                ui.set_opacity(1.);
                ui.set_width(size.x);
                ui.set_max_height(size.y);
                ui.spacing_mut().item_spacing.y = 0.;
                let palette = Palette::of(ui);
                let mut scroll = ScrollArea::vertical()
                    .id_salt(self.id.with("rows"))
                    .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
                    .min_scrolled_height(0.)
                    .max_height(size.y)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        Frame::NONE
                            .inner_margin(self.padding)
                            .show(ui, content)
                            .inner
                    });
                VerticalScrollBar::new()
                    .interactive(false)
                    .fade(false)
                    .track_padding(Margin::symmetric(0, 16))
                    .right_to_left(self.rtl)
                    .attach(ui, &mut scroll);
                (scroll.inner, scroll.id, palette)
            });
        let (inner, scroll, palette) = area.inner;
        let settled = place(area.response.rect.height().min(size.y));
        let actual = self.clip(anchor, settled, state.motion.fraction());
        if actual.min.distance(frame.min) > 0.5 || (actual.height() - frame.height()).abs() > 0.5 {
            ctx.request_repaint();
        }
        state.picture = Some(Picture {
            origin: area.response.rect.min,
            settled,
            rows: take_rows(ctx, layer, start),
            palette,
            scroll,
        });
        area.response.rect = actual;
        area.response.interact_rect = actual.intersect(host);
        InnerResponse {
            inner,
            response: area.response,
        }
    }
}

fn take_rows(ctx: &Context, layer: LayerId, start: usize) -> Arc<[ClippedShape]> {
    ctx.graphics_mut(|graphics| {
        let list = graphics.entry(layer);
        let mut rows = Vec::new();
        for i in start..list.next_idx().0 {
            list.mutate_shape(ShapeIdx(i), |item| {
                let shape = std::mem::replace(&mut item.shape, Shape::Noop);
                if !matches!(shape, Shape::Noop) {
                    rows.push(ClippedShape {
                        clip_rect: item.clip_rect,
                        shape,
                    });
                }
            });
        }
        rows.into()
    })
}

impl Picture {
    fn paint(&self, ctx: &Context, layer: LayerId, host: Rect, frame: Rect, surface: GlassSurface) {
        let painter = ctx.layer_painter(layer).with_clip_rect(host);
        painter.add(surface.popup_face(&painter, self.palette, frame));
        let delta = frame.min - self.origin;
        for row in self.rows.iter() {
            let clip = row.clip_rect.translate(delta).intersect(frame);
            if clip.is_positive() {
                let mut shape = row.shape.clone();
                shape.translate(delta);
                painter.with_clip_rect(clip).add(shape);
            }
        }
    }
}
