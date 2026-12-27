// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from ListPopup.kt, ListPopupLayout.kt, OverlayListPopup.kt,
// PopupPointerInput.kt and ScrollBar.kt (Apache-2.0).

//! An anchored list in the current egui viewport. Call `show` every frame,
//! including during dismissal, so the exit animation can finish.
//!
//! ```
//! fn choose(ui: &mut egui::Ui, selected: &mut usize) {
//!     let anchor = ui.button("Theme");
//!     let names = ["System", "Light", "Dark"];
//!     miuix::list_popup::OverlayListPopup::new(&anchor)
//!         .show_rows(names.len(), |ui, i| {
//!             if ui.selectable_label(*selected == i, names[i]).clicked() {
//!                 *selected = i;
//!                 ui.close();
//!             }
//!         });
//! }
//! ```

mod layout;
mod motion;
#[cfg(test)]
mod tests;

pub use layout::ListPopupAlign;
pub(crate) use layout::pivot;
pub(crate) use motion::{Motion, fade};

use crate::{
    Colors, Palette,
    geometry::fill_squircle,
    menus::{block_popup_background, popup_dismissed},
};
use egui::{
    Color32, Context, Frame, Id, InnerResponse, Key, LayerId, Modifiers, Order, Popup,
    PopupCloseBehavior, Rect, Response, ScrollArea, Shape, Ui, Vec2,
    emath::{RectAlign, TSTransform},
    epaint::ClippedShape,
    layers::ShapeIdx,
    pos2,
    scroll_area::ScrollBarVisibility,
    vec2,
};
use std::sync::Arc;

pub(crate) fn present(anchor: &Response) -> bool {
    let key = Popup::default_response_id(anchor).with("miuix.list");
    anchor.ctx.data(|d| d.get_temp::<State>(key).is_some())
}

/// The overlay host uses the same implementation as [`ListPopup`].
pub type OverlayListPopup<'a> = ListPopup<'a>;

/// A scrollable menu with an optional dimmed backdrop and a directional reveal.
#[must_use = "Call show or show_rows every frame"]
pub struct ListPopup<'a> {
    anchor: &'a Response,
    open: Option<&'a mut bool>,
    align: ListPopupAlign,
    rtl: bool,
    margin: Option<Vec2>,
    bounds: Rect,
    dim: bool,
    window: bool,
    measured_size: Option<Vec2>,
    min_width: f32,
    max_height: Option<f32>,
    back: f32,
    dismiss: Option<Box<dyn FnOnce() + 'a>>,
    finished: Option<Box<dyn FnOnce() + 'a>>,
}

impl<'a> ListPopup<'a> {
    pub fn new(anchor: &'a Response) -> Self {
        Self {
            anchor,
            open: None,
            align: ListPopupAlign::Start,
            rtl: false,
            margin: None,
            bounds: anchor.ctx.screen_rect(),
            dim: true,
            window: false,
            measured_size: None,
            min_width: 200.,
            max_height: None,
            back: 0.,
            dismiss: None,
            finished: None,
        }
    }

    /// Route the current pass to the native dialog surface of a supporting host.
    /// The same UI can be rendered in a single viewport for offscreen tests.
    pub fn window(mut self, enabled: bool) -> Self {
        self.window = enabled;
        self
    }

    pub(crate) fn measured_size(mut self, size: Vec2) -> Self {
        self.measured_size = Some(size);
        self
    }

    /// Optionally bind visibility to application state. Anchor clicks still toggle it.
    pub fn open(mut self, open: &'a mut bool) -> Self {
        self.open = Some(open);
        self
    }

    pub fn align(mut self, align: ListPopupAlign) -> Self {
        self.align = align;
        self
    }

    /// Mirror the horizontal alignment and the scrollbar.
    pub fn rtl(mut self, rtl: bool) -> Self {
        self.rtl = rtl;
        self
    }

    /// Extra clearance from the anchor and host edges, in points.
    pub fn margins(mut self, margins: Vec2) -> Self {
        if margins.is_finite() {
            self.margin = Some(margins.max(Vec2::ZERO));
        }
        self
    }

    /// Constrain the overlay to a nested scaffold or a safe area in screen coordinates.
    pub fn bounds(mut self, rect: Rect) -> Self {
        self.bounds = self.bounds.intersect(rect);
        self
    }

    pub fn enable_window_dim(mut self, enabled: bool) -> Self {
        self.dim = enabled;
        self
    }

    /// Defaults to 200 points. Larger minimums can exceed the usual 288-point cap.
    pub fn min_width(mut self, width: f32) -> Self {
        if width.is_finite() {
            self.min_width = width.max(200.);
        }
        self
    }

    pub fn max_height(mut self, height: f32) -> Self {
        if height.is_finite() {
            self.max_height = Some(height.max(50.));
        }
        self
    }

    /// Supply the platform's predictive back fraction. Return to zero to cancel
    /// with a spring, or close the popup when the gesture commits.
    pub fn back_progress(mut self, progress: f32) -> Self {
        if progress.is_finite() {
            self.back = progress.clamp(0., 1.);
        }
        self
    }

    pub fn on_dismiss_request(mut self, f: impl FnOnce() + 'a) -> Self {
        self.dismiss = Some(Box::new(f));
        self
    }

    /// Called once after the 150 ms exit completes. Reopening cancels it.
    pub fn on_dismiss_finished(mut self, f: impl FnOnce() + 'a) -> Self {
        self.finished = Some(Box::new(f));
        self
    }

    /// Lay out variable-height rows with a viewport sized to the first eight.
    pub fn show_rows(
        mut self,
        count: usize,
        mut row: impl FnMut(&mut Ui, usize),
    ) -> Option<InnerResponse<()>> {
        let id = Popup::default_response_id(self.anchor).with("list.first-eight");
        let measured = self.anchor.ctx.data(|d| d.get_temp::<Vec2>(id));
        if count > 8
            && let Some(size) = measured
        {
            self.max_height = Some(
                self.max_height
                    .unwrap_or(f32::INFINITY)
                    .min(size.y.max(50.)),
            );
        }
        self.show(|ui| {
            for i in 0..count {
                row(ui, i);
                if i == 7 && count > 8 {
                    let size = ui.min_size();
                    ui.set_max_width(size.x);
                    if measured != Some(size) {
                        ui.data_mut(|d| d.insert_temp(id, size));
                        ui.ctx().request_repaint();
                    }
                }
            }
        })
    }

    /// Toggle on the anchor, dismiss on outside tap, Escape, back, or `ui.close()`.
    /// During the exit only the retained drawing is painted, so this returns `None`.
    pub fn show<R>(mut self, content: impl FnOnce(&mut Ui) -> R) -> Option<InnerResponse<R>> {
        let ctx = &self.anchor.ctx;
        let id = Popup::default_response_id(self.anchor);
        let key = id.with("miuix.list");
        let layer = LayerId::new(Order::Foreground, id);
        let mut state = ctx
            .data_mut(|d| d.remove_temp::<State>(key))
            .unwrap_or_default();
        let was_open = Popup::is_id_open(ctx, id);
        let allowed = self.anchor.enabled() && self.bounds.is_positive();
        let external_close = self.open.as_deref() == Some(&false) && !self.anchor.clicked();
        if !allowed || external_close {
            Popup::close_id(ctx, id);
        } else if self.anchor.clicked() {
            Popup::toggle_id(ctx, id);
        } else if was_open {
            if popup_dismissed(ctx, id)
                || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::BrowserBack))
            {
                Popup::close_id(ctx, id);
            }
        } else if self.open.as_deref() == Some(&true) && !state.motion.open {
            Popup::open_id(ctx, id);
        }

        let mut response = None;
        if Popup::is_id_open(ctx, id) {
            response = self.layout(id, layer, &mut state, content);
        }
        let live = Popup::is_id_open(ctx, id);
        if let Some(open) = self.open.as_deref_mut() {
            *open = live;
        }
        if !live {
            state.picture.as_ref()?;
            if response.is_some() {
                // Custom rows can call ui.close() after registration. Rebuild the
                // hit map now, before the next contact tests this frame's widgets.
                ctx.request_discard("Release dismissed list popup targets");
            }
            if let Some(focused) = ctx.memory(|m| m.focused())
                && ctx
                    .read_response(focused)
                    .is_some_and(|r| r.layer_id == layer)
            {
                ctx.memory_mut(|m| m.surrender_focus(focused));
            }
            if (was_open || response.is_some())
                && allowed
                && !external_close
                && let Some(dismiss) = self.dismiss.take()
            {
                dismiss();
            }
        }
        let now = ctx.input(|i| i.time);
        state
            .motion
            .update(now, live, self.back, ctx.style().animation_time > 0.);
        if state.motion.finished() {
            if let Some(picture) = state.picture {
                ctx.data_mut(|d| d.remove::<egui::scroll_area::State>(picture.scroll));
            }
            if let Some(finished) = self.finished {
                finished();
            }
            return response;
        }
        if self.window {
            crate::menus::request_window(ctx);
        }
        if let Some(picture) = &state.picture {
            picture.paint(ctx, layer, self.bounds, &state.motion, self.dim);
        }
        if state.motion.moving() {
            ctx.request_repaint();
        }
        ctx.data_mut(|d| d.insert_temp(key, state));
        response
    }

    fn layout<R>(
        &self,
        id: Id,
        layer: LayerId,
        state: &mut State,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> Option<InnerResponse<R>> {
        let ctx = &self.anchor.ctx;
        let popup = Popup::from_response(self.anchor);
        let anchor = popup.get_anchor_rect()?;
        let margin = self.margin.unwrap_or_else(|| self.align.margins());
        let width = (self.bounds.width() - 2. * margin.x).max(1.);
        let min = self.min_width.min(width);
        let max = self.min_width.max(288.).min(width);
        let height = self
            .max_height
            .unwrap_or(self.bounds.height() - 2. * margin.y)
            .min(self.bounds.height())
            .max(1.);
        let height = if self.window {
            height.min((self.bounds.height() - 2. * margin.y).max(1.))
        } else {
            height
        };
        let expected = self
            .measured_size
            .or_else(|| popup.get_expected_size())
            .unwrap_or(vec2(min, 50.));
        let size = vec2(expected.x.clamp(min, max), expected.y.max(50.).min(height));
        let max = if self.measured_size.is_some() {
            size.x
        } else {
            max
        };
        let pos = self
            .align
            .position(anchor, self.bounds, size, margin, self.rtl);
        let start = ctx.graphics_mut(|g| g.entry(layer).next_idx().0);
        let output = popup
            .open_memory(None)
            .at_position(pos)
            .align(RectAlign::BOTTOM_START)
            .align_alternatives(&[])
            .frame(Frame::NONE)
            .width(max)
            .close_behavior(PopupCloseBehavior::IgnoreClicks)
            .show(|ui| {
                ui.set_clip_rect(self.bounds);
                block_popup_background(ui, id);
                // The surface and rows share the same alpha track.
                ui.set_opacity(1.);
                ui.spacing_mut().item_spacing.y = 0.;
                ui.set_max_size(vec2(max, height));
                ui.set_min_size(vec2(min, height.min(50.)));
                let palette = Palette::of(ui);
                let dim = Colors::installed(ui).map_or_else(
                    || Color32::from_black_alpha(if palette.dark { 153 } else { 77 }),
                    |c| c.window_dimming,
                );
                let scroll = ScrollArea::vertical()
                    .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
                    .max_height(height)
                    .min_scrolled_height(0.)
                    .show(ui, |ui| {
                        ui.set_min_width(min);
                        content(ui)
                    });
                paint_thumb(ui, &scroll, palette.on_surface, self.rtl);
                (scroll.inner, scroll.id, palette.surface_container, dim)
            })?;
        let (inner, scroll, surface, dim) = output.inner;
        let area = output.response.rect;
        let actual = self
            .align
            .position(anchor, self.bounds, area.size(), margin, self.rtl);
        if expected != area.size() && actual.distance(area.min) > 1. {
            ctx.request_repaint();
        }
        state.picture = Some(Picture {
            area,
            pivot: layout::pivot(anchor, area),
            scroll,
            surface,
            dim,
            rows: ctx.graphics_mut(|g| {
                let list = g.entry(layer);
                let mut rows = Vec::new();
                for index in start..list.next_idx().0 {
                    list.mutate_shape(ShapeIdx(index), |entry| {
                        let shape = std::mem::replace(&mut entry.shape, Shape::Noop);
                        if !matches!(shape, Shape::Noop) {
                            rows.push(ClippedShape {
                                clip_rect: entry.clip_rect,
                                shape,
                            });
                        }
                    });
                }
                rows.into()
            }),
        });
        Some(InnerResponse {
            inner,
            response: output.response,
        })
    }
}

#[derive(Clone, Default)]
struct State {
    motion: Motion,
    picture: Option<Picture>,
}

#[derive(Clone)]
struct Picture {
    area: Rect,
    pivot: egui::Pos2,
    scroll: Id,
    surface: Color32,
    dim: Color32,
    rows: Arc<[ClippedShape]>,
}

impl Picture {
    fn paint(&self, ctx: &Context, layer: LayerId, bounds: Rect, motion: &Motion, dim: bool) {
        let (progress, alpha, dim_alpha) = motion.values();
        let mut painter = ctx.layer_painter(layer).with_clip_rect(bounds);
        if dim && dim_alpha > 0. {
            painter.rect_filled(bounds, 0., self.dim.gamma_multiply(dim_alpha));
        }
        if progress <= 0. || alpha <= 0. {
            return;
        }
        // Preserve scale overshoot but clamp the directional clip to the panel.
        let scale = 0.15 + 0.85 * progress;
        let transform = TSTransform::new(self.pivot.to_vec2() * (1. - scale), scale);
        let mut visible = self.area;
        let t = progress.min(1.);
        visible.min.y = egui::lerp(self.pivot.y..=self.area.top(), t);
        visible.max.y = egui::lerp(self.pivot.y..=self.area.bottom(), t);
        visible = transform.mul_rect(visible);
        let filter = crate::menus::popup_filter(ctx);
        let start = painter.add(Shape::Noop);
        if filter.is_none() {
            painter.set_opacity(alpha);
        }
        fill_squircle(&painter, visible, 16. * scale, self.surface);
        for row in self.rows.iter() {
            let clip = visible.intersect(transform.mul_rect(row.clip_rect));
            if clip.is_positive() {
                let mut shape = row.shape.clone();
                if scale != 1. {
                    shape.transform(transform);
                }
                painter.with_clip_rect(clip).add(shape);
            }
        }
        if let Some(filter) = filter {
            let path = crate::nav::NavSourceShape::Corners([16. * scale; 4]).outline(visible, true);
            if path.len() >= 3 {
                filter(&painter, start, &path, alpha);
            }
        }
    }
}

// A non-interactive scrollbar with 12 points of track padding at each end.
pub(crate) fn paint_thumb<R>(
    ui: &Ui,
    scroll: &egui::scroll_area::ScrollAreaOutput<R>,
    ink: Color32,
    rtl: bool,
) {
    let rect = scroll.inner_rect;
    let track = rect.height() - 24.;
    let overflow = scroll.content_size.y - rect.height();
    if overflow <= 0. || track <= 0. {
        return;
    }
    let height = (track * rect.height() / scroll.content_size.y)
        .max(36.)
        .min(track);
    let t = (scroll.state.offset.y / overflow).clamp(0., 1.);
    let x = if rtl {
        rect.left() + 3.46
    } else {
        rect.right() - 3.46 - 3.64
    };
    let position = pos2(x, rect.top() + 12. + t * (track - height));
    let thumb = Rect::from_min_size(position, vec2(3.64, height));
    ui.painter().rect_filled(thumb, 2., ink.gamma_multiply(0.1));
}
