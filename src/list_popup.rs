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
mod lifecycle;
mod motion;
mod recording;
#[cfg(test)]
mod tests;

pub use layout::ListPopupAlign;
pub(crate) use layout::pivot;
pub(crate) use lifecycle::{store_popup_state, store_popup_with_input, viewport_key};
pub(crate) use motion::{Motion, fade};
pub(crate) use recording::{RecordedRows, fit_recording, replay_rows};

use crate::{
    Colors, Palette,
    geometry::fill_squircle,
    menus::{MenuLayout, MenuPlacement, host::Host},
};
use egui::{
    Color32, Context, Frame, Id, InnerResponse, Key, LayerId, Modifiers, Popup, PopupCloseBehavior,
    Rect, Response, ScrollArea, Shape, Ui, Vec2,
    emath::{RectAlign, TSTransform},
    pos2,
    scroll_area::ScrollBarVisibility,
    vec2,
};

pub(crate) fn present(anchor: &Response) -> bool {
    let key = viewport_key(
        &anchor.ctx,
        Popup::default_response_id(anchor).with("miuix.list"),
    );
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
    pub(crate) expansion: Option<Box<dyn FnOnce(bool) + 'a>>,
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
            expansion: None,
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

    pub(crate) fn host(&self) -> Host {
        Host::new(
            &self.anchor.ctx,
            Popup::default_response_id(self.anchor),
            self.bounds,
            self.window,
        )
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
        self,
        count: usize,
        mut row: impl FnMut(&mut Ui, usize),
    ) -> Option<InnerResponse<()>> {
        self.show_inner(count > 8, |ui, measured| {
            for i in 0..count {
                row(ui, i);
                if i == 7 && count > 8 {
                    let size = ui.min_size();
                    ui.set_max_width(size.x);
                    if *measured != Some(size) {
                        *measured = Some(size);
                        ui.ctx().request_repaint();
                    }
                }
            }
        })
    }

    /// Toggle on the anchor, dismiss on outside tap, Escape, back, or `ui.close()`.
    /// During the exit only the retained drawing is painted, so this returns `None`.
    pub fn show<R>(self, content: impl FnOnce(&mut Ui) -> R) -> Option<InnerResponse<R>> {
        self.show_inner(false, |ui, _| content(ui))
    }

    fn show_inner<R>(
        mut self,
        limit_rows: bool,
        content: impl FnOnce(&mut Ui, &mut Option<Vec2>) -> R,
    ) -> Option<InnerResponse<R>> {
        let ctx = &self.anchor.ctx;
        let host = self.host();
        let id = host.id;
        let key = viewport_key(ctx, id.with("miuix.list"));
        let layer = host.layer;
        let stored = ctx.data_mut(|d| d.remove_temp::<State>(key));
        let was_open = host.is_open(ctx);
        if stored.is_none()
            && !was_open
            && !self.anchor.clicked()
            && self.open.as_deref() != Some(&true)
        {
            // A custom row may have closed without animation and left its
            // hit layer offscreen for exactly one input pass.
            if ctx.layer_transform_to_global(layer).is_some() {
                ctx.set_transform_layer(layer, TSTransform::IDENTITY);
            }
            return None;
        }
        let mut state = stored.unwrap_or_default();
        let now = ctx.input(|i| i.time);
        let animate = ctx.style().animation_time > 0.;
        let was_visible = state.motion.open;
        let allowed = self.anchor.enabled() && self.bounds.is_positive();
        let external_close = self.open.as_deref() == Some(&false) && !self.anchor.clicked();
        if !allowed || external_close || (was_open && self.anchor.clicked()) {
            if was_open || state.motion.open {
                host.close(ctx);
            }
        } else if self.anchor.clicked() {
            Popup::open_id(ctx, id);
        } else if was_open {
            let back = host.takes_back(ctx)
                && ctx.input_mut(|i| {
                    i.consume_key(Modifiers::NONE, Key::Escape)
                        || i.consume_key(Modifiers::NONE, Key::BrowserBack)
                });
            // The previous frame's reveal owns the current pointer event. A
            // click in another scaffold never reached this popup's backdrop.
            let outside = host.tap(ctx).is_some_and(|p| {
                state.picture.as_ref().is_some_and(|picture| {
                    !picture.layout.reveal(state.motion.values().0).1.contains(p)
                })
            });
            if back || outside {
                host.close(ctx);
                if back {
                    self.anchor.request_focus();
                }
            }
        } else if self.open.as_deref() == Some(&true) && !state.motion.open {
            Popup::open_id(ctx, id);
        } else if state.motion.open {
            host.close(ctx);
        }

        let mut response = None;
        if host.is_open(ctx) {
            host.keep_open(ctx);
            state.motion.update(now, true, self.back, animate);
            let mut measured = state.first_eight.take().filter(|_| limit_rows);
            if let Some(size) = measured {
                self.max_height = Some(
                    self.max_height
                        .unwrap_or(f32::INFINITY)
                        .min(size.y.max(50.)),
                );
            }
            response = self.layout(id, layer, &mut state, |ui| content(ui, &mut measured));
            state.first_eight = measured;
            host.consume_scroll(ctx);
        }
        let live = host.is_open(ctx);
        if was_visible != live
            && let Some(changed) = self.expansion.take()
        {
            changed(live);
        }
        if let Some(open) = self.open.as_deref_mut() {
            *open = live;
        }
        if !live {
            if response.is_some() {
                // A custom row can call ui.close() after all its siblings and the
                // backdrop were registered. egui hit-tests these widgets at the
                // start of the next pass. Move just the input layer offscreen
                // until then, even if the host only allows one pass per frame.
                let shift = TSTransform::from_translation(vec2(ctx.screen_rect().width() * 2., 0.));
                let transform = ctx.layer_transform_to_global(layer).unwrap_or_default();
                ctx.set_transform_layer(layer, shift * transform);
                ctx.request_repaint();
            } else if ctx.layer_transform_to_global(layer).is_some() {
                ctx.set_transform_layer(layer, TSTransform::IDENTITY);
            }
            state.picture.as_ref()?;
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
            state.motion.update(now, false, self.back, animate);
        }
        if state.motion.finished() {
            if let Some(picture) = state.picture {
                ctx.data_mut(|d| d.remove::<egui::scroll_area::State>(picture.scroll));
            }
            if response.is_some() {
                store_popup_with_input(ctx, key, None::<State>, [None; 2], Some(layer));
            }
            if let Some(finished) = self.finished {
                finished();
            }
            return response;
        }
        if self.window {
            crate::menus::request_window(ctx);
        }
        if let Some(picture) = &mut state.picture {
            if response.is_none() {
                picture.rows.refresh(ctx);
            }
            // Replay in host coordinates so the compositor, dim and retained
            // exit drawing are independent of the live hit-test transform.
            let replay = LayerId::new(layer.order, layer.id.with("list.picture"));
            ctx.set_sublayer(layer, replay);
            picture.paint(ctx, replay, &self, &state.motion);
        }
        if state.motion.moving() {
            ctx.request_repaint();
        }
        let scroll = state.picture.as_ref().map(|picture| picture.scroll);
        let transformed = ctx.layer_transform_to_global(layer).map(|_| layer);
        store_popup_with_input(ctx, key, Some(state), [scroll, None], transformed);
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
        let popup = Popup::from_response(self.anchor).id(layer.id);
        let anchor = popup.get_anchor_rect()?;
        let placement = MenuPlacement::new(anchor, self.bounds)
            .align(self.align)
            .rtl(self.rtl)
            .margin(self.margin.unwrap_or_else(|| self.align.margins()))
            .min_width(self.min_width)
            .max_height(self.max_height.unwrap_or(f32::INFINITY))
            .constrain_height_to_viewport(self.window);
        let constraints = placement.constraints();
        let expected = self
            .measured_size
            .or_else(|| popup.get_expected_size())
            .unwrap_or(constraints.min);
        let layout = placement.primary(expected);
        let max = if self.measured_size.is_some() {
            layout.rect.size()
        } else {
            constraints.max
        };
        let progress = state.motion.values().0;
        let start = ctx.graphics_mut(|g| g.entry(layer).next_idx().0);
        let output = popup
            // The host controls back priority. An egui memory-backed popup
            // would independently close every visible pane on Escape.
            .open(true)
            .at_position(layout.rect.min)
            .align(RectAlign::BOTTOM_START)
            .align_alternatives(&[])
            .frame(Frame::NONE)
            .width(max.x)
            .close_behavior(PopupCloseBehavior::IgnoreClicks)
            .show(|ui| {
                let (transform, visible) = layout.reveal(progress);
                ctx.set_transform_layer(layer, transform);
                let local = transform.inverse();
                let host = local * self.bounds;
                ui.set_clip_rect(host);
                crate::menus::block_popup_background(ui, id, host);
                // Scale the pointer coordinates with the drawing, and clip the
                // row hit rectangles to the same directional reveal band.
                ui.shrink_clip_rect(local * visible);
                // The surface and rows share the same alpha track.
                ui.set_opacity(1.);
                ui.spacing_mut().item_spacing.y = 0.;
                ui.set_max_size(max);
                ui.set_min_size(constraints.min);
                let palette = Palette::of(ui);
                let dim = Colors::installed(ui).map_or_else(
                    || Color32::from_black_alpha(if palette.dark { 153 } else { 77 }),
                    |c| c.window_dimming,
                );
                let scroll = ScrollArea::vertical()
                    .id_salt(viewport_key(ctx, Id::new("miuix.list.scroll")))
                    .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
                    .max_height(max.y)
                    .min_scrolled_height(0.)
                    .show(ui, |ui| {
                        ui.set_min_width(constraints.min.x);
                        content(ui)
                    });
                paint_thumb(ui, &scroll, palette.on_surface, self.rtl);
                (
                    scroll.inner,
                    scroll.id,
                    palette.surface_container,
                    dim,
                    ui.will_parent_close(),
                )
            })?;
        let (inner, scroll, surface, dim, close) = output.inner;
        if close {
            self.host().close(ctx);
        }
        let area = output.response.rect;
        if layout
            .rect
            .min
            .distance(area.min)
            .max(layout.rect.max.distance(area.max))
            * ctx.pixels_per_point()
            > 1.
            && state
                .picture
                .as_ref()
                .is_none_or(|previous| previous.layout.rect != area)
        {
            ctx.request_repaint();
        }
        let previous = state.picture.take().map(|p| p.rows);
        state.picture = Some(Picture {
            layout: MenuLayout::resolve(anchor, area),
            scroll,
            surface,
            dim,
            rows: RecordedRows::capture(ctx, layer, start, self.bounds, previous),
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
    first_eight: Option<Vec2>,
}

#[derive(Clone)]
struct Picture {
    layout: MenuLayout,
    scroll: Id,
    surface: Color32,
    dim: Color32,
    rows: RecordedRows,
}

impl Picture {
    fn reveal(&self, popup: &ListPopup<'_>, progress: f32) -> (TSTransform, Rect) {
        if self.rows.host == popup.bounds {
            return self.layout.reveal(progress);
        }
        // During dismissal there is no live layout. Resolve the pivot again
        // against the current anchor, then map the original rows and clips.
        let anchor = Popup::from_response(popup.anchor)
            .get_anchor_rect()
            .unwrap_or(popup.anchor.rect);
        let area = self.layout.rect;
        let fit = fit_recording(area.size(), popup.bounds.size());
        let size = area.size() * fit;
        let min = popup.align.position(
            anchor,
            popup.bounds,
            size,
            popup.margin.unwrap_or_else(|| popup.align.margins()),
            popup.rtl,
        );
        let place = TSTransform::new(min.to_vec2() - area.min.to_vec2() * fit, fit);
        let layout = MenuLayout::resolve(anchor, Rect::from_min_size(min, size));
        let (reveal, visible) = layout.reveal(progress);
        (reveal * place, visible)
    }

    fn paint(&self, ctx: &Context, layer: LayerId, popup: &ListPopup<'_>, motion: &Motion) {
        let bounds = popup.bounds;
        if !bounds.is_positive() {
            return;
        }
        let (progress, alpha, dim_alpha) = motion.values();
        let mut painter = ctx.layer_painter(layer).with_clip_rect(bounds);
        if popup.dim && dim_alpha > 0. {
            painter.rect_filled(bounds, 0., self.dim.gamma_multiply(dim_alpha));
        }
        if progress <= 0. || alpha <= 0. {
            return;
        }
        let (transform, visible) = self.reveal(popup, progress);
        let scale = transform.scaling;
        let filter = crate::menus::popup_filter(ctx);
        let start = painter.add(Shape::Noop);
        if filter.is_none() {
            painter.set_opacity(alpha);
        }
        fill_squircle(&painter, visible, 16. * scale, self.surface);
        replay_rows(&painter, &self.rows.shapes, visible, transform);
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
