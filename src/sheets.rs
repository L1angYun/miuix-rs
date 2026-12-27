// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//
// Rust adaptation of the Apache-2.0 OverlayBottomSheet.kt,
// BottomSheetContentLayout.kt and SheetMotion.kt.

//! Bottom-anchored modal sheets with a pinned header and a scrollable body.

use crate::{
    Palette,
    geometry::{fill_squircle, squircle_shape},
};
use egui::{
    Align, Align2, Color32, Context, CursorIcon, FontId, Frame, Id, Layout, Modal, Rect,
    ScrollArea, Sense, Shape, Ui, UiBuilder, Vec2, vec2,
};
use std::{f32::consts::TAU, hash::Hash};

/// The standard sheet travels the viewport height. The launcher variant
/// travels just its own measured height and has a firmer rebound.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SheetMotion {
    #[default]
    Default,
    Glass,
}

/// State reported by [`BottomSheet::show`] on this frame.
#[derive(Debug)]
pub struct BottomSheetResponse<R> {
    /// The body result while the sheet is on screen, including during its exit.
    pub inner: Option<R>,
    /// The surface bounds before clipping to the viewport.
    pub rect: Option<Rect>,
    /// A gesture, click, Escape or `ui.close()` changed the caller's flag.
    pub dismiss_requested: bool,
    /// True once, when the sheet leaves the screen. Reopening cancels this event.
    pub finished: bool,
}

type Action<'a> = Box<dyn FnOnce(&mut Ui) + 'a>;

/// A modal sheet. Keep calling `show` every frame, even when the open flag is
/// false, so a closing sheet can finish animating. Use a stable, unique ID.
///
/// ```
/// # let ctx = egui::Context::default();
/// # let mut open = true;
/// # let _ = ctx.run(Default::default(), |ctx| {
/// miuix::sheets::BottomSheet::new("notifications")
///     .title("Notifications")
///     .end_action(|ui| {
///         if ui.button("Done").clicked() { ui.close(); }
///     })
///     .show(ctx, &mut open, |ui| ui.label("No new messages"));
/// # });
/// ```
#[must_use = "Call show on the sheet each frame"]
pub struct BottomSheet<'a> {
    id: Id,
    title: Option<&'a str>,
    start: Option<Action<'a>>,
    end: Option<Action<'a>>,
    background: Option<Color32>,
    handle: Option<Color32>,
    dim: Option<Color32>,
    dim_enabled: bool,
    radius: f32,
    max_width: f32,
    outside: Vec2,
    inside: Vec2,
    dismissible: bool,
    nested: bool,
    motion: SheetMotion,
}

/// Name used for the in-viewport surface in the Compose API.
pub type OverlayBottomSheet<'a> = BottomSheet<'a>;

impl<'a> BottomSheet<'a> {
    pub fn new(id: impl Hash) -> Self {
        Self {
            id: Id::new(("miuix_sheet", id)),
            title: None,
            start: None,
            end: None,
            background: None,
            handle: None,
            dim: None,
            dim_enabled: true,
            radius: 28.,
            max_width: 640.,
            outside: Vec2::ZERO,
            inside: vec2(24., 0.),
            dismissible: true,
            nested: true,
            motion: SheetMotion::Default,
        }
    }

    pub fn title(mut self, title: &'a str) -> Self {
        self.title = Some(title);
        self
    }

    /// Header actions can call `ui.close()` even when dismissal gestures are disabled.
    pub fn start_action(mut self, action: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.start = Some(Box::new(action));
        self
    }

    pub fn end_action(mut self, action: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.end = Some(Box::new(action));
        self
    }

    pub fn background_color(mut self, color: Color32) -> Self {
        self.background = Some(color);
        self
    }

    pub fn drag_handle_color(mut self, color: Color32) -> Self {
        self.handle = Some(color);
        self
    }

    pub fn enable_window_dim(mut self, enabled: bool) -> Self {
        self.dim_enabled = enabled;
        self
    }

    pub fn dim_color(mut self, color: Color32) -> Self {
        self.dim = Some(color);
        self
    }

    pub fn corner_radius(mut self, points: f32) -> Self {
        self.radius = points.max(0.);
        self
    }

    pub fn sheet_max_width(mut self, points: f32) -> Self {
        self.max_width = points.max(1.);
        self
    }

    /// Horizontal gutter on each side, and safe space above a full-height sheet.
    pub fn outside_margin(mut self, margin: Vec2) -> Self {
        self.outside = margin.max(Vec2::ZERO);
        self
    }

    /// Horizontal body padding and space below the last item.
    pub fn inside_margin(mut self, margin: Vec2) -> Self {
        self.inside = margin.max(Vec2::ZERO);
        self
    }

    /// Gate dismissal by dragging, clicking the backdrop or pressing Escape.
    pub fn allow_dismiss(mut self, allow: bool) -> Self {
        self.dismissible = allow;
        self
    }

    /// A downward pull that starts at the top of the body can move the sheet.
    pub fn enable_nested_scroll(mut self, enabled: bool) -> Self {
        self.nested = enabled;
        self
    }

    pub fn motion(mut self, motion: SheetMotion) -> Self {
        self.motion = motion;
        self
    }

    pub fn show<R>(
        mut self,
        ctx: &Context,
        open: &mut bool,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> BottomSheetResponse<R> {
        let mut result = BottomSheetResponse {
            inner: None,
            rect: None,
            dismiss_requested: false,
            finished: false,
        };
        let key = self.id.with("motion");
        let screen = ctx.screen_rect();
        let window_h = screen.height().max(1.);
        let animate = ctx.style().animation_time > 0.;
        let mut state = match ctx.data(|d| d.get_temp::<State>(key)) {
            Some(state) => state,
            None if *open => State::new(window_h),
            None => return result,
        };
        if *open && state.phase.closing() {
            state.begin(Phase::Opening);
        } else if !*open && !state.phase.closing() {
            state.begin(Phase::Closing);
        }
        let handle_id = self.id.with("handle");
        let body_id = self.id.with("body");
        let frame = ctx.cumulative_frame_nr();
        if state.frame != frame {
            state.frame = frame;
            if *open && state.gesture(ctx, handle_id, body_id, self.dismissible, self.nested) {
                result.dismiss_requested = true;
                *open = false;
                state.begin(Phase::Fling);
            }
            let dt = ctx.input(|i| i.stable_dt);
            state.advance(dt, window_h, self.motion, animate);
        }
        if state.phase.closing() && (!animate || state.y >= state.height) {
            ctx.data_mut(|d| d.remove::<State>(key));
            result.finished = true;
            return result;
        }
        let width = (screen.width().min(self.max_width) - 2. * self.outside.x).max(1.);
        let max_h = (window_h - self.outside.y).max(1.);
        let offset = state.y.max(state.height - window_h);
        let area = Modal::default_area(self.id)
            .anchor(Align2::CENTER_BOTTOM, vec2(0., offset))
            .constrain(false)
            .fade_in(false)
            .default_size(vec2(width, max_h));
        let dim = if self.dim_enabled {
            self.dim
                .unwrap_or_else(|| {
                    Color32::from_black_alpha(if ctx.style().visuals.dark_mode {
                        153
                    } else {
                        77
                    })
                })
                .gamma_multiply(state.opacity(self.dismissible))
        } else {
            Color32::TRANSPARENT
        };
        let modal = Modal::new(self.id)
            .area(area)
            .backdrop_color(dim)
            .frame(Frame::NONE)
            .show(ctx, |ui| {
                if state.phase.closing() {
                    ui.disable();
                }
                let p = Palette::of(ui);
                let bg = self.background.unwrap_or_else(|| {
                    if p.dark {
                        p.background
                    } else if p.surface.intensity() < p.surface_container.intensity() {
                        p.surface
                    } else {
                        p.surface_container_high
                    }
                });
                ui.set_width(width);
                ui.set_max_height(max_h);
                let shape = ui.painter().add(Shape::Noop);
                let x = self.inside.x.min((width - 1.) * 0.5);
                let bottom = self.inside.y.min((max_h - 24.).max(0.));
                let bounds = ui.available_rect_before_wrap().shrink2(vec2(x, 0.));
                let mut column = ui.new_child(UiBuilder::new().max_rect(bounds));
                column.set_width(bounds.width());
                let spacing = column.spacing().item_spacing.y;
                column.spacing_mut().item_spacing.y = 0.;
                self.header(&mut column, handle_id, p);
                column.spacing_mut().item_spacing.y = spacing;
                let available = column.available_rect_before_wrap();
                let height = (available.height() - bottom).max(1.);
                if self.nested && self.dismissible {
                    // Register first so the body's own controls have priority.
                    column.interact(available, body_id, Sense::drag());
                }
                let scroll = ScrollArea::vertical()
                    .id_salt("content")
                    .max_height(height)
                    .min_scrolled_height(1.)
                    .auto_shrink([false, true])
                    .show(&mut column, content);
                state.scroll_y = scroll.state.offset.y;
                state.scroll_drag = Some(scroll.id.with("area"));
                let h = (column.min_rect().height() + bottom).min(max_h);
                ui.set_height(h);
                let mut surface = ui.min_rect();
                // Extending below the viewport leaves only the two rounded top
                // corners visible and fills the lower edge during overscroll.
                let radius = self.radius.min(width * 0.5).min(h);
                surface.max.y = screen.bottom().max(surface.bottom()) + radius * 2.;
                ui.painter().set(shape, squircle_shape(surface, radius, bg));
                scroll.inner
            });
        let rect = modal.response.rect;
        if (rect.height() - state.height).abs() > 0.5 {
            if state.phase == Phase::Opening && self.motion == SheetMotion::Glass {
                let ratio = rect.height() / state.height;
                state.y *= ratio;
                state.velocity *= ratio;
            }
            ctx.request_repaint();
        }
        state.height = rect.height().max(1.);
        if *open && (modal.response.should_close() || (self.dismissible && modal.should_close())) {
            *open = false;
            result.dismiss_requested = true;
            state.begin(Phase::Closing);
        }
        result.rect = Some(rect);
        result.inner = Some(modal.inner);
        if !*open && !animate {
            result.finished = true;
            ctx.data_mut(|d| d.remove::<State>(key));
            ctx.request_repaint();
        } else {
            if state.moving() {
                ctx.request_repaint();
            }
            ctx.data_mut(|d| d.insert_temp(key, state));
        }
        result
    }

    fn header(&mut self, ui: &mut Ui, id: Id, p: Palette) {
        let (_, strip) = ui.allocate_space(vec2(ui.available_width(), 24.));
        let handle = ui
            .interact(strip, id, Sense::drag())
            .on_hover_cursor(CursorIcon::Grab);
        let held = handle.is_pointer_button_down_on();
        let duration = if ui.style().animation_time <= 0. {
            0.
        } else if held {
            0.10
        } else {
            0.15
        };
        let t = ui
            .ctx()
            .animate_bool_with_time(id.with("press"), held, duration);
        let size = vec2((45. + 10. * t).min(strip.width()), 4. * (1. + 0.15 * t));
        let color = self.handle.unwrap_or(if p.dark {
            Color32::WHITE
        } else {
            Color32::BLACK
        });
        fill_squircle(
            ui.painter(),
            Rect::from_center_size(strip.center(), size),
            2.,
            color
                .to_opaque()
                .gamma_multiply(if held { 0.35 } else { 0.2 }),
        );
        if self.title.is_none() && self.start.is_none() && self.end.is_none() {
            return;
        }
        ui.add_space(6.);
        let height = if self.start.is_some() || self.end.is_some() {
            40.
        } else {
            22.
        };
        let (_, row) = ui.allocate_space(vec2(ui.available_width(), height));
        let mut inset = 0.0_f32;
        for (right, action) in [(false, self.start.take()), (true, self.end.take())] {
            if let Some(action) = action {
                let layout = if right {
                    Layout::right_to_left(Align::Center)
                } else {
                    Layout::left_to_right(Align::Center)
                };
                let mut slot =
                    ui.new_child(UiBuilder::new().id_salt(right).max_rect(row).layout(layout));
                action(&mut slot);
                inset = inset.max(slot.min_size().x + 6.);
            }
        }
        if let Some(title) = self.title {
            let text_rect = row.shrink2(vec2(inset, 0.));
            if text_rect.is_positive() {
                let mut job = egui::text::LayoutJob::simple_singleline(
                    title.to_owned(),
                    FontId::proportional(18.),
                    p.on_surface,
                );
                job.wrap = egui::text::TextWrapping::truncate_at_width(text_rect.width());
                let text = ui.painter().layout_job(job);
                let at = Align2::CENTER_CENTER
                    .align_size_within_rect(text.size(), text_rect)
                    .min;
                ui.painter().galley(at, text, p.on_surface);
            }
        }
        ui.add_space(12.);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Opening,
    Settling,
    Closing,
    Fling,
}

impl Phase {
    fn closing(self) -> bool {
        matches!(self, Self::Closing | Self::Fling)
    }
}

#[derive(Clone, Copy)]
struct Drag {
    last: f32,
    body: bool,
    pending: bool,
}

#[derive(Clone, Copy)]
struct State {
    phase: Phase,
    frame: u64,
    y: f32,
    velocity: f32,
    height: f32,
    scroll_y: f32,
    scroll_drag: Option<Id>,
    drag: Option<Drag>,
    dim_start: f32,
    dim: f32,
    elapsed: f32,
}

impl State {
    fn new(height: f32) -> Self {
        Self {
            phase: Phase::Opening,
            frame: u64::MAX,
            y: height,
            velocity: 0.,
            height,
            scroll_y: 0.,
            scroll_drag: None,
            drag: None,
            dim_start: 0.,
            dim: 0.,
            elapsed: 0.,
        }
    }

    fn begin(&mut self, phase: Phase) {
        if phase == Phase::Closing {
            // A scrim tap must stop an active rebound without jumping upward.
            self.dim = self.opacity(true);
            self.velocity = self.velocity.max(0.);
        }
        self.dim_start = self.dim;
        self.elapsed = 0.;
        self.phase = phase;
        self.drag = None;
    }

    fn opacity(&self, dismissible: bool) -> f32 {
        if dismissible && matches!(self.phase, Phase::Settling | Phase::Fling) {
            self.dim * (1. - self.y / self.height).clamp(0., 1.)
        } else {
            self.dim
        }
    }

    fn moving(&self) -> bool {
        self.phase.closing()
            || self.dim < 1.
            || (self.drag.is_none() && (self.y != 0. || self.velocity != 0.))
    }

    fn gesture(&mut self, ctx: &Context, handle: Id, body: Id, allow: bool, nested: bool) -> bool {
        let (origin, position, down, released, velocity, cancelled) = ctx.input(|i| {
            (
                i.pointer.press_origin(),
                i.pointer.interact_pos(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.pointer.velocity().y,
                !i.focused
                    || i.events.iter().any(|e| {
                        matches!(
                            e,
                            egui::Event::Touch {
                                phase: egui::TouchPhase::Cancel,
                                ..
                            }
                        )
                    }),
            )
        });
        if cancelled {
            self.drag = None;
            return false;
        }
        if let (Some(id), Some(start)) = (ctx.drag_started_id(), origin)
            && down
        {
            // Decide eligibility once, before any scroll delta is applied.
            // A pull that started mid-list remains a list gesture to the end.
            let from_body = id == body || Some(id) == self.scroll_drag;
            if id == handle || (from_body && allow && nested && self.scroll_y < 0.5) {
                self.drag = Some(Drag {
                    last: start.y,
                    body: from_body,
                    pending: from_body,
                });
            }
        }
        let Some(mut drag) = self.drag.take() else {
            return false;
        };
        if drag.body && (!nested || !allow) {
            return false;
        }
        if let Some(pos) = position {
            let delta = pos.y - drag.last;
            if drag.pending && delta < 0. {
                return false;
            }
            if delta != 0. {
                if self.phase != Phase::Settling {
                    self.begin(Phase::Settling);
                }
                drag.pending = false;
                drag.last = pos.y;
                self.velocity = 0.;
                self.y = drag_offset(self.y, delta, allow);
                if drag.body {
                    self.y = self.y.max(0.);
                }
            }
        }
        if down {
            self.drag = Some(drag);
        } else if !drag.pending && released {
            self.velocity = if allow { velocity } else { velocity.min(0.) };
            return should_dismiss(self.y, velocity, allow);
        }
        false
    }

    fn advance(&mut self, dt: f32, viewport: f32, motion: SheetMotion, animate: bool) {
        let glass = motion == SheetMotion::Glass;
        let closing = self.phase.closing();
        self.elapsed += dt;
        let duration = if closing { 0.25 } else { 0.30 };
        let t = if animate {
            (self.elapsed / duration).min(1.)
        } else {
            1.
        };
        let fade = if closing && glass {
            t.powi(3)
        } else {
            1. - (1. - t).powi(3)
        };
        self.dim = match self.phase {
            Phase::Fling => self.dim_start,
            Phase::Closing => self.dim_start * (1. - fade),
            _ => self.dim_start + (1. - self.dim_start) * fade,
        };
        if self.drag.is_some_and(|d| !d.pending) {
            return;
        }
        let target = match self.phase {
            Phase::Closing if glass => self.height,
            Phase::Closing | Phase::Fling => viewport,
            _ => 0.,
        };
        if !animate {
            self.y = target;
            self.velocity = 0.;
            return;
        }
        let (damping, response) = match self.phase {
            Phase::Settling if glass => (0.85, 0.35),
            Phase::Settling => (0.85, 0.4),
            Phase::Fling if !glass => (0.85, 0.4),
            _ => (0.9, 0.38),
        };
        // Exact underdamped response of the upstream Folme springs. Keep the
        // incoming velocity so an interrupted slide continues smoothly.
        let omega = TAU / response;
        let decay = damping * omega;
        let frequency = (omega * omega - decay * decay).sqrt();
        let envelope = (-decay * dt).exp();
        let (sin, cos) = (frequency * dt).sin_cos();
        let s = sin / frequency;
        let x = self.y - target;
        let v = self.velocity;
        self.y = target + envelope * (x * cos + (v + decay * x) * s);
        self.velocity = envelope * (v * cos - (omega * omega * x + decay * v) * s);
        if (self.y - target).abs() < 0.01 && self.velocity.abs() < 0.01 * omega {
            self.y = target;
            self.velocity = 0.;
        }
    }
}

fn drag_offset(offset: f32, delta: f32, allow: bool) -> f32 {
    if offset + delta < 0. {
        (offset + delta * 0.1).min(0.)
    } else if !allow {
        (offset + delta.min(delta * 0.1)).max(0.)
    } else {
        offset + delta
    }
}

fn should_dismiss(offset: f32, velocity: f32, allow: bool) -> bool {
    allow && (velocity > 800. || (offset > 150. && velocity > -800.))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_damping_and_release_velocity() {
        assert_eq!(drag_offset(0., -80., true), -8.);
        assert_eq!(drag_offset(0., 80., false), 8.);
        assert_eq!(drag_offset(8., -5., false), 3.);
        assert!(!should_dismiss(150., 800., true));
        assert!(should_dismiss(151., 0., true));
        assert!(should_dismiss(10., 801., true));
        assert!(!should_dismiss(160., -800., true));
        assert!(!should_dismiss(180., 900., false));
    }

    #[test]
    fn scrim_exit_interrupts_rebound_and_reopening_preserves_position() {
        let mut s = State::new(240.);
        s.advance(1., 600., SheetMotion::Default, false);
        s.begin(Phase::Settling);
        s.y = 90.;
        s.advance(0.02, 600., SheetMotion::Default, true);
        assert!(s.velocity < 0.);
        let (y, dim) = (s.y, s.opacity(true));
        s.begin(Phase::Closing);
        assert_eq!(s.opacity(true), dim);
        s.advance(0.016, 600., SheetMotion::Default, true);
        assert!(s.y > y);
        let y = s.y;
        s.begin(Phase::Opening);
        assert_eq!(s.y, y);
        for _ in 0..90 {
            s.advance(1. / 60., 600., SheetMotion::Default, true);
        }
        assert_eq!((s.y, s.dim), (0., 1.));
    }

    #[test]
    fn explicit_close_works_when_dismiss_gestures_are_disabled() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut open = true;
        let mut finished = 0;
        let mut draws = 0;
        for frame in 0..4 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(800., 600.))),
                    ..Default::default()
                },
                |ctx| {
                    let r =
                        BottomSheet::new("test")
                            .allow_dismiss(false)
                            .show(ctx, &mut open, |ui| {
                                draws += 1;
                                ui.add_space(120.);
                                if frame == 2 {
                                    ui.close();
                                }
                            });
                    if frame == 1 {
                        assert_eq!(r.rect.unwrap().width(), 640.);
                    }
                    if r.finished {
                        finished += 1;
                    }
                    if frame == 3 {
                        assert!(r.inner.is_none());
                    }
                },
            );
        }
        assert!(!open);
        assert_eq!(finished, 1);
        assert!(draws >= 3);
    }
}
