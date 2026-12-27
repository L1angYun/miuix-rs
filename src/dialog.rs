// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from DialogContentLayout.kt, OverlayDialog.kt and WindowDialog.kt (Apache-2.0).

//! Bottom-aligned phone dialogs and centered desktop dialogs.

mod motion;
use crate::{Colors, geometry::squircle_shape, nav::NavSourceShape, typography::TextStyle};
use egui::{
    Align, Align2, Color32, Context, Frame, Id, Key, LayerId, Margin, Modal, ModalResponse,
    Modifiers, Order, Rect, ScrollArea, Shape, Ui, Vec2, emath::TSTransform, epaint::ClippedShape,
    layers::ShapeIdx, vec2,
};
use motion::Motion;
use std::sync::Arc;

/// Adaptive modal. Use [Self::show_open] every frame for animated entry,
/// predictive back, exit and a one-shot completion signal.
pub struct Dialog<'a> {
    title: &'a str,
    summary: Option<&'a str>,
    id: Id,
    centered: Option<bool>,
    window: bool,
    inside: Vec2,
    outside: Vec2,
    vertical_insets: Vec2,
    horizontal_insets: Vec2,
    inset_padding: bool,
    min_body_height: f32,
    max_width: f32,
    radius: f32,
    dim: bool,
    dismissible: bool,
    back: f32,
    scroll: bool,
    fill: Option<Color32>,
    title_color: Option<Color32>,
    summary_color: Option<Color32>,
}

pub struct DialogResponse<R> {
    /// No live widgets are created during exit.
    pub inner: Option<R>,
    /// Drawn bounds including the slide and scale.
    pub rect: Option<Rect>,
    pub dismiss_requested: bool,
    /// True only on the transition to completely hidden.
    pub finished: bool,
}

#[derive(Clone, Default)]
struct State {
    motion: Motion,
    picture: Option<Picture>,
}

#[derive(Clone)]
struct Picture {
    rect: Rect,
    radius: f32,
    slide: f32,
    content: Arc<[ClippedShape]>,
    dim: Color32,
}

#[derive(Clone, Copy)]
struct Bounds {
    centered: bool,
    width: f32,
    height: f32,
    top: f32,
    bottom: f32,
    offset_x: f32,
    margin: Margin,
}
impl Bounds {
    fn new(d: &Dialog<'_>, screen: Vec2) -> Self {
        let centered = d.centered.unwrap_or(screen.x >= 840. && screen.y >= 480.);
        let sides = if d.inset_padding {
            d.horizontal_insets
        } else {
            Vec2::ZERO
        };
        let left = sides.x.min((screen.x - 1.).max(0.));
        let right = sides.y.min((screen.x - left - 1.).max(0.));
        let width = (screen.x - left - right - 2. * d.outside.x).clamp(1., d.max_width);
        // The status/caption/cutout top inset is applied outside optional
        // system-bar padding in DialogContentLayout.
        let top = d.vertical_insets.x.min((screen.y - 1.).max(0.));
        let lower = if d.inset_padding {
            d.vertical_insets.y
        } else {
            0.
        };
        let bottom = (d.outside.y + lower).min((screen.y - top - 1.).max(0.));
        let available = (screen.y - top - bottom).max(1.);
        let height = if centered {
            available.min((screen.y * 2. / 3.).max(1.))
        } else {
            available
        };
        let inside = d.inside.min((vec2(width, height) - Vec2::splat(1.)) * 0.5);
        Self {
            centered,
            width,
            height,
            top,
            bottom,
            offset_x: (left - right) * 0.5,
            margin: Margin::symmetric(inside.x as i8, inside.y as i8),
        }
    }
}
impl<'a> Dialog<'a> {
    pub fn new(title: &'a str) -> Self {
        Self {
            title,
            summary: None,
            id: Id::new(("miuix_dialog", title)),
            centered: None,
            window: false,
            inside: Vec2::splat(24.),
            outside: Vec2::splat(12.),
            vertical_insets: Vec2::ZERO,
            horizontal_insets: Vec2::ZERO,
            inset_padding: true,
            min_body_height: 0.,
            max_width: 420.,
            radius: 32.,
            dim: true,
            dismissible: true,
            back: 0.,
            scroll: true,
            fill: None,
            title_color: None,
            summary_color: None,
        }
    }
    pub fn id(mut self, id: Id) -> Self {
        self.id = id;
        self
    }
    pub fn summary(mut self, text: &'a str) -> Self {
        self.summary = Some(text);
        self
    }
    pub fn large_screen(mut self, value: bool) -> Self {
        self.centered = Some(value);
        self
    }
    /// The host should call [crate::take_window_popup] after Context::run.
    pub fn window(mut self, value: bool) -> Self {
        self.window = value;
        self
    }
    pub fn max_width(mut self, width: f32) -> Self {
        if width.is_finite() && width >= 1. {
            self.max_width = width;
        }
        self
    }
    pub fn corner_radius(mut self, points: f32) -> Self {
        self.radius = points.clamp(0., 256.);
        self
    }
    pub fn inside_margin(mut self, margin: Vec2) -> Self {
        self.inside = margin.max(Vec2::ZERO);
        self
    }
    pub fn outside_margin(mut self, margin: Vec2) -> Self {
        self.outside = margin.max(Vec2::ZERO);
        self
    }
    /// Logical points unavailable within the viewport. Supply the largest
    /// status/caption/cutout top inset and the bottom space occupied by
    /// navigation bars or the keyboard, counting overlapping areas only once.
    pub fn window_insets(mut self, top: f32, bottom: f32) -> Self {
        self.vertical_insets = vec2(top, bottom).max(Vec2::ZERO);
        self
    }
    /// Physical left and right system-bar insets in logical points.
    pub fn horizontal_insets(mut self, left: f32, right: f32) -> Self {
        self.horizontal_insets = vec2(left, right).max(Vec2::ZERO);
        self
    }
    /// Control automatic system-bar and keyboard padding. The safe top
    /// margin is independent of this switch, as in DialogContentLayout.
    pub fn default_window_insets_padding(mut self, enabled: bool) -> Self {
        self.inset_padding = enabled;
        self
    }
    pub fn enable_window_dim(mut self, value: bool) -> Self {
        self.dim = value;
        self
    }
    pub fn allow_dismiss(mut self, value: bool) -> Self {
        self.dismissible = value;
        self
    }
    pub fn back_progress(mut self, value: f32) -> Self {
        if value.is_finite() {
            self.back = value.clamp(0., 1.);
        }
        self
    }
    pub fn background_color(mut self, value: Color32) -> Self {
        self.fill = Some(value);
        self
    }
    pub fn title_color(mut self, value: Color32) -> Self {
        self.title_color = Some(value);
        self
    }
    pub fn summary_color(mut self, value: Color32) -> Self {
        self.summary_color = Some(value);
        self
    }
    /// Set to false when the body supplies its own scrollable region and pinned actions.
    pub fn scrollable(mut self, value: bool) -> Self {
        self.scroll = value;
        self
    }

    /// For a body with its own scroller, allow the whole dialog to scroll
    /// if the measured header leaves less than this much room for the body.
    pub fn min_body_height(mut self, points: f32) -> Self {
        self.min_body_height = points.max(0.);
        self
    }

    /// Synchronous modal. Call only while visible and inspect ModalResponse::should_close.
    pub fn show<R>(self, ctx: &Context, content: impl FnOnce(&mut Ui) -> R) -> ModalResponse<R> {
        let bounds = Bounds::new(&self, ctx.screen_rect().size());
        if self.window {
            crate::menus::request_window(ctx);
        }
        self.layout(ctx, bounds, 0., None, content)
    }

    fn layout<R>(
        &self,
        ctx: &Context,
        b: Bounds,
        slide: f32,
        record: Option<&mut State>,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> ModalResponse<R> {
        let (anchor, dy) = if b.centered {
            (Align2::CENTER_CENTER, (b.top - b.bottom) / 2.)
        } else {
            (Align2::CENTER_BOTTOM, slide - b.bottom)
        };
        let area = Modal::default_area(self.id)
            .anchor(anchor, vec2(b.offset_x, dy))
            .default_size(vec2(b.width, b.height))
            .constrain(false)
            .fade_in(false);
        Modal::new(self.id)
            .area(area)
            .frame(Frame::NONE)
            .backdrop_color(Color32::TRANSPARENT)
            .show(ctx, |ui| {
                let c = Colors::of(ui);
                let dim = if self.dim {
                    c.window_dimming
                } else {
                    Color32::TRANSPARENT
                };
                let screen = ctx.screen_rect();
                let layer = ui.layer_id();
                ui.set_clip_rect(screen);
                ui.set_width(b.width);
                ui.set_max_height(b.height);
                if record.is_none() {
                    ui.painter().rect_filled(screen, 0., dim);
                }
                let start = ui.painter().add(Shape::Noop);
                let body = Frame::NONE.inner_margin(b.margin).show(ui, |ui| {
                    let max_h = (b.height - b.margin.sum().y).max(1.);
                    ui.set_max_height(max_h);
                    let width = ui.available_width().max(1.);
                    let headers = [
                        (
                            self.title,
                            TextStyle::new(18.).medium(),
                            self.title_color.unwrap_or(c.on_background),
                        ),
                        (
                            self.summary.unwrap_or(""),
                            TextStyle::new(16.),
                            self.summary_color.unwrap_or(c.on_surface_secondary),
                        ),
                    ]
                    .map(|(label, style, ink)| {
                        if label.is_empty() {
                            return None;
                        }
                        let mut job = style.layout_job(ui, label, ink, width);
                        job.halign = Align::Center;
                        Some((label, ui.painter().layout_job(job), ink))
                    });
                    let header_h: f32 = headers
                        .iter()
                        .flatten()
                        .map(|(_, g, _)| g.size().y + 12.)
                        .sum();
                    let draw = |ui: &mut Ui| {
                        let old = ui.spacing().item_spacing.y;
                        ui.spacing_mut().item_spacing.y = 0.;
                        for (label, galley, ink) in headers.into_iter().flatten() {
                            let (rect, hit) = ui.allocate_exact_size(
                                vec2(width, galley.size().y),
                                egui::Sense::hover(),
                            );
                            hit.widget_info(|| {
                                egui::WidgetInfo::labeled(egui::WidgetType::Label, true, label)
                            });
                            ui.painter().galley(
                                rect.center() - galley.rect.center().to_vec2(),
                                galley,
                                ink,
                            );
                            ui.add_space(12.);
                        }
                        ui.spacing_mut().item_spacing.y = old;
                        content(ui)
                    };
                    if self.scroll || header_h + self.min_body_height > max_h {
                        ScrollArea::vertical()
                            .id_salt(self.id.with("body"))
                            .max_height(max_h)
                            .min_scrolled_height(0.)
                            .auto_shrink([false, true])
                            .show(ui, draw)
                            .inner
                    } else {
                        draw(ui)
                    }
                });
                let rect = body.response.rect;
                let radius = self.radius.min(rect.size().min_elem() * 0.5);
                ui.painter().set(
                    start,
                    squircle_shape(rect, radius, self.fill.unwrap_or(c.background)),
                );
                if let Some(state) = record {
                    let content = ctx.graphics_mut(|g| {
                        let list = g.entry(layer);
                        let mut commands = Vec::new();
                        for index in start.0..list.next_idx().0 {
                            list.mutate_shape(ShapeIdx(index), |entry| {
                                let shape = std::mem::replace(&mut entry.shape, Shape::Noop);
                                if !matches!(shape, Shape::Noop) {
                                    commands.push(ClippedShape {
                                        clip_rect: entry.clip_rect,
                                        shape,
                                    });
                                }
                            });
                        }
                        commands.into()
                    });
                    state.picture = Some(Picture {
                        rect,
                        radius,
                        slide,
                        content,
                        dim,
                    });
                }
                body.inner
            })
    }

    /// Drive the modal with caller-owned visibility. No content callback
    /// runs while the captured panel is exiting. Reopen to reverse the exit.
    pub fn show_open<R>(
        self,
        ctx: &Context,
        open: &mut bool,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> DialogResponse<R> {
        let mut out = DialogResponse {
            inner: None,
            rect: None,
            dismiss_requested: false,
            finished: false,
        };
        let key = self.id.with("solid.dialog");
        let stored = ctx.data_mut(|d| d.remove_temp::<State>(key));
        if !*open && stored.is_none() {
            return out;
        }
        let mut state = stored.unwrap_or_default();
        let b = Bounds::new(&self, ctx.screen_rect().size());
        let distance = state.picture.as_ref().map_or(b.height, |p| p.rect.height()) + b.bottom;
        let back = if self.dismissible { self.back } else { 0. };
        let now = ctx.input(|i| i.time);
        let animate = ctx.style().animation_time > 0.;
        state
            .motion
            .update(now, *open, b.centered, back, distance, animate);
        if *open {
            let slide = if b.centered {
                0.
            } else {
                state.motion.slide(distance, ctx.pixels_per_point())
            };
            let modal = self.layout(ctx, b, slide, Some(&mut state), content);
            let close = modal.response.should_close()
                || (self.dismissible
                    && (modal.should_close()
                        || (modal.is_top_modal
                            && !modal.any_popup_open
                            && ctx
                                .input_mut(|i| i.consume_key(Modifiers::NONE, Key::BrowserBack)))));
            out.inner = Some(modal.inner);
            if close {
                out.dismiss_requested = true;
                *open = false;
                state
                    .motion
                    .update(now, false, b.centered, back, distance, animate);
                ctx.request_repaint();
            }
        }
        if state.motion.finished() {
            out.finished = true;
            return out;
        }
        if self.window {
            crate::menus::request_window(ctx);
        }
        if let Some(pic) = &state.picture {
            out.rect = Some(pic.paint(ctx, self.id, state.motion, b));
        }
        if state.motion.moving() {
            ctx.request_repaint();
        }
        ctx.data_mut(|d| d.insert_temp(key, state));
        out
    }
}

impl Picture {
    fn paint(&self, ctx: &Context, id: Id, m: Motion, b: Bounds) -> Rect {
        let screen = ctx.screen_rect();
        let layer = LayerId::new(Order::Foreground, id);
        let mut painter = ctx.layer_painter(layer).with_clip_rect(screen);
        painter.rect_filled(
            screen,
            0.,
            self.dim.gamma_multiply(m.dim * (1. - m.back_dim)),
        );
        let ppp = ctx.pixels_per_point();
        let (trans, alpha) = if b.centered {
            let scale = m.scale(self.rect.size().max_elem() * ppp);
            (
                TSTransform::new(self.rect.center().to_vec2() * (1. - scale), scale),
                m.position.clamp(0., 1.),
            )
        } else {
            let dy = m.slide(self.rect.height() + b.bottom, ppp) - self.slide;
            (TSTransform::from_translation(vec2(0., dy)), 1.)
        };
        let visible = trans * self.rect;
        if self.content.is_empty() || alpha <= 0. || !visible.intersects(screen) {
            return visible;
        }
        let filter = crate::menus::popup_filter(ctx);
        let start = painter.add(Shape::Noop);
        if filter.is_none() {
            painter.set_opacity(alpha);
        }
        for entry in self.content.iter() {
            let clip = visible.intersect(trans * entry.clip_rect).intersect(screen);
            if clip.is_positive() {
                let mut shape = entry.shape.clone();
                if trans != TSTransform::IDENTITY {
                    shape.transform(trans);
                }
                painter.with_clip_rect(clip).add(shape);
            }
        }
        if let Some(filter) = filter {
            let path =
                NavSourceShape::Corners([self.radius * trans.scaling; 4]).outline(visible, true);
            if path.len() >= 3 {
                filter(&painter, start, &path, alpha);
            }
        }
        visible
    }
}

#[cfg(test)]
mod tests;
