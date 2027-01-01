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
//!     miuix::list_popup::OverlayListPopup::new_in(ui, &anchor)
//!         .show_rows(names.len(), |ui, i| {
//!             if ui.selectable_label(*selected == i, names[i]).clicked() {
//!                 *selected = i;
//!                 ui.close();
//!             }
//!         });
//! }
//! ```

mod custom;
mod inert;
mod layout;
mod lifecycle;
mod motion;
mod recording;
#[cfg(test)]
mod tests;

pub use custom::PopupLayout;
pub use inert::paint_inert_popup;
pub(crate) use inert::{inert_popup_ui, isolate_input};
pub use layout::{ListPopupAlign, PopupPosition, PopupPositionProvider};
pub(crate) use layout::{pivot, safe_bounds, valid_margins};
pub(crate) use lifecycle::{
    store_popup_state, store_popup_with_input, take_window_pass, viewport_key,
};
pub(crate) use motion::{Motion, fade};
pub(crate) use recording::{RecordedRows, fit_recording, replay_rows};

use crate::{
    Colors, Palette, Squircle,
    menus::{MenuLayout, MenuPlacement, host::Host},
};
use egui::{
    Color32, Context, Frame, Id, InnerResponse, LayerId, Popup, PopupCloseBehavior, Rect, Response,
    ScrollArea, Shape, Ui, Vec2,
    emath::{GuiRounding, RectAlign, TSTransform},
    epaint::MarginF32,
    pos2,
    scroll_area::ScrollBarVisibility,
    vec2,
};

// A smaller viewport can clip a focused row without changing focus. Only
// follow a row that was visible, so resizing does not undo manual scrolling.
pub(crate) fn keep_popup_focus_visible(ui: &Ui) {
    let Some(id) = ui.memory(|m| m.focused()) else {
        return;
    };
    let layer = ui.layer_id();
    let target = ui.ctx().viewport(|vp| {
        let old = vp.prev_pass.widgets.get(id)?;
        let row = vp.this_pass.widgets.get(id)?;
        (row.enabled
            && row.layer_id == layer
            && old.interact_rect.contains(old.rect.center())
            && !row.interact_rect.contains_rect(row.rect))
        .then_some(row.rect)
    });
    if let Some(rect) = target {
        ui.scroll_to_rect(rect, None);
        if ui.style().animation_time <= 0. {
            ui.ctx()
                .request_discard("Show focused popup row after resize");
        }
    }
}

pub(crate) fn present(anchor: &Response) -> bool {
    let key = viewport_key(
        &anchor.ctx,
        Popup::default_response_id(anchor).with("miuix.list"),
    );
    anchor.ctx.data(|d| d.get_temp::<State>(key).is_some())
}

/// The overlay host uses the same implementation as [`ListPopup`].
pub type OverlayListPopup<'a> = ListPopup<'a>;

pub(crate) enum Visibility<'a> {
    Automatic,
    Bound(&'a mut bool),
    Controlled(bool),
}

impl Visibility<'_> {
    pub(crate) fn requested(&self) -> Option<bool> {
        match self {
            Self::Automatic => None,
            Self::Bound(open) => Some(**open),
            Self::Controlled(open) => Some(*open),
        }
    }

    pub(crate) fn controlled(&self) -> bool {
        matches!(self, Self::Controlled(_))
    }
}

/// A scrollable menu with an optional dimmed backdrop and a directional reveal.
#[must_use = "Call show or show_rows every frame"]
pub struct ListPopup<'a> {
    anchor: &'a Response,
    corners: Squircle,
    pub(crate) visibility: Visibility<'a>,
    align: ListPopupAlign,
    rtl: bool,
    margin: Option<MarginF32>,
    provider: Option<&'a PopupPositionProvider<'a>>,
    bounds: Rect,
    dim: bool,
    window: bool,
    window_frame: Option<crate::WindowComponentFrame>,
    measured_size: Option<Vec2>,
    min_width: f32,
    max_height: Option<f32>,
    back: f32,
    pub(crate) expansion: Option<Box<dyn FnOnce(bool) + 'a>>,
    dismiss: Option<Box<dyn FnOnce() + 'a>>,
    finished: Option<Box<dyn FnOnce() + 'a>>,
}

impl<'a> ListPopup<'a> {
    /// Carry the owner's corners and reading direction across the detached UI.
    /// Both overlay and window placement respect [crate::WindowComponentFrame]
    /// insets. An overlay's backdrop still covers its entire host.
    pub fn new_in(ui: &Ui, anchor: &'a Response) -> Self {
        Self {
            corners: Squircle::of(ui),
            rtl: crate::controls::reading_rtl(ui),
            window_frame: crate::WindowComponentFrame::of(ui),
            ..Self::new(anchor)
        }
    }

    /// An anchor alone has no UI stack. Use [Self::new_in] for local themes.
    /// Built-in placement follows the full layout rect through scrolling.
    /// A custom [Self::position_provider] receives the clipped hit rect.
    pub fn new(anchor: &'a Response) -> Self {
        Self {
            anchor,
            corners: Squircle::default(),
            visibility: Visibility::Automatic,
            align: ListPopupAlign::Start,
            rtl: false,
            margin: None,
            provider: None,
            bounds: anchor.ctx.screen_rect(),
            dim: true,
            window: false,
            window_frame: None,
            measured_size: None,
            min_width: 200.,
            max_height: None,
            back: 0.,
            expansion: None,
            dismiss: None,
            finished: None,
        }
    }

    /// Override both the reveal outline and the default for detached rows.
    pub fn squircle_enabled(mut self, enabled: bool) -> Self {
        self.corners = Squircle::new(enabled);
        self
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
        self.visibility = Visibility::Bound(open);
        self
    }

    /// Let the caller handle the trigger, for example a secondary click.
    /// Dismissal is a request only. Keep passing true to decline the request.
    pub fn visible(mut self, visible: bool) -> Self {
        self.visibility = Visibility::Controlled(visible);
        self
    }

    pub fn align(mut self, align: ListPopupAlign) -> Self {
        self.align = align;
        self
    }

    /// Mirror the horizontal alignment, scrollbar and Miuix row direction.
    pub fn rtl(mut self, rtl: bool) -> Self {
        self.rtl = rtl;
        self
    }

    /// Extra clearance from the anchor and host edges, in points.
    pub fn margins(self, margins: Vec2) -> Self {
        self.margin_sides(margins.into())
    }

    /// Set independent physical left, right, top and bottom clearances.
    pub fn margin_sides(mut self, margins: MarginF32) -> Self {
        if let Some(valid) = valid_margins(margins) {
            self.margin = Some(valid);
        }
        self
    }

    /// Choose the primary menu's top-left corner after measuring its viewport.
    /// The result stays inside the host, respecting margins when they fit.
    /// Non-finite coordinates fall back to the built-in placement.
    /// Supply a pure function, called once per live, nonempty layout pass.
    ///
    /// Center the menu under its button while keeping a right toolbar clear.
    /// ```
    /// fn show(anchor: &egui::Response, toolbar: egui::Rect) {
    ///     miuix::ListPopup::new(anchor)
    ///         .position_provider(&|p| {
    ///             let mut pos = p.default_position();
    ///             pos.x = (p.anchor.center().x - p.size.x / 2.).min(toolbar.left() - p.size.x);
    ///             pos
    ///         })
    ///         .show(|ui| { ui.label("Actions"); });
    /// }
    /// ```
    pub fn position_provider(mut self, provider: &'a PopupPositionProvider<'a>) -> Self {
        self.provider = Some(provider);
        self
    }

    /// Limit the popup and the overlay dismiss area to the nearest [crate::Scaffold].
    /// The default host is the whole viewport. Passing the trigger's UI here
    /// accounts for translated and scaled panes. Any explicit [Self::bounds]
    /// still apply. Without a scaffold the current bounds stay unchanged.
    ///
    /// ```
    /// fn local_actions(ui: &mut egui::Ui) {
    ///     let anchor = ui.button("Actions");
    ///     miuix::OverlayListPopup::new_in(ui, &anchor)
    ///         .in_scaffold(ui)
    ///         .show(|ui| { ui.label("Local actions"); });
    /// }
    /// ```
    pub fn in_scaffold(self, ui: &Ui) -> Self {
        if let Some(bounds) = crate::menus::scaffold_bounds(ui) {
            self.bounds(bounds)
        } else {
            self
        }
    }

    /// Constrain the popup and dimming to a scaffold or safe area in screen coordinates.
    /// In [Self::window] mode a tap in the surrounding frame still dismisses
    /// the popup, even with dimming disabled.
    pub fn bounds(mut self, rect: Rect) -> Self {
        self.bounds = self.bounds.intersect(rect);
        self
    }

    pub(crate) fn content_bounds(&self) -> Rect {
        self.window_frame.map_or(self.bounds, |frame| {
            self.bounds
                .intersect(frame.bounds(self.anchor.ctx.screen_rect()))
        })
    }

    pub(crate) fn host(&self) -> Host {
        Host::new(
            &self.anchor.ctx,
            Popup::default_response_id(self.anchor),
            // WindowComponentHost catches frame padding outside its clipped
            // content. A local overlay only owns its own scaffold.
            if self.window {
                self.anchor.ctx.screen_rect()
            } else {
                self.bounds
            },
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
                        ui.ctx()
                            .request_discard("Fit the first eight list popup rows");
                        if !ui.ctx().will_discard() {
                            ui.ctx().request_repaint();
                        }
                    }
                }
            }
        })
    }

    /// By default, toggle on the anchor and dismiss on outside tap, Escape, back, or `ui.close()`.
    /// During the exit only the retained drawing is painted, so this returns `None`.
    /// An immediate reopen after closing on pointer-down can also return
    /// `None` for one pass while the backdrop releases the old row's press.
    pub fn show<R>(self, content: impl FnOnce(&mut Ui) -> R) -> Option<InnerResponse<R>> {
        self.show_inner(false, |ui, _| content(ui))
    }

    fn show_inner<R>(
        mut self,
        limit_rows: bool,
        content: impl FnOnce(&mut Ui, &mut Option<Vec2>) -> R,
    ) -> Option<InnerResponse<R>> {
        let ctx = &self.anchor.ctx;
        // ListPopupLayout intersects the frame with the host only for
        // placement. Its outside-tap target still fills the scaffold.
        let host = self.host();
        self.bounds = self.content_bounds();
        let id = host.id;
        let key = viewport_key(ctx, id.with("miuix.list"));
        let layer = host.layer;
        let stored = ctx.data_mut(|d| d.remove_temp::<State>(key));
        let was_open = host.is_open(ctx);
        let controlled = self.visibility.controlled();
        let clicked = !controlled && self.anchor.clicked();
        let requested = self.visibility.requested();
        if stored.is_none() && !was_open && !clicked && requested != Some(true) {
            // A custom row may have closed without animation and left its
            // hit layer offscreen for exactly one input pass.
            if ctx.layer_transform_to_global(layer).is_some() {
                release_inactive_area(ctx, layer);
            }
            return None;
        }
        let mut state = stored.unwrap_or_default();
        let now = ctx.input(|i| i.time);
        let animate = ctx.style().animation_time > 0.;
        let was_visible = state.motion.open;
        // Once the old id has been retired, a delayed release has no
        // target. Host::tap would otherwise treat it as an outside tap.
        let old_press = state.releasing_press;
        if old_press {
            state.releasing_press =
                ctx.input(|i| i.pointer.any_down() && !i.pointer.any_released());
        }
        let has_room = self.bounds.is_positive();
        let allowed =
            self.anchor.enabled() && (has_room || (!host.window && host.bounds.is_positive()));
        let external_close = requested == Some(false) && !clicked;
        let preview = host.preview(
            ctx,
            self.back,
            allowed && !was_open && (clicked || (requested == Some(true) && !was_visible)),
        );
        let mut dismiss_requested = false;
        let mut corner_tap = false;
        if !allowed || external_close || (was_open && clicked) {
            if was_open || state.motion.open {
                host.close(ctx);
            }
        } else if clicked {
            Popup::open_id(ctx, id);
        } else if was_open {
            let back = host.takes_back(ctx) && ctx.input_mut(crate::nav::take_discrete_back);
            // The previous frame's reveal owns the current pointer event. A
            // click in another scaffold never reached this popup's backdrop.
            let tap = if old_press { None } else { host.tap(ctx) };
            let outside = tap.is_some_and(|p| {
                corner_tap = self.window
                    && self
                        .window_frame
                        .is_some_and(|frame| frame.clipped_corner(ctx.screen_rect(), p));
                if corner_tap {
                    return !ctx.input(crate::controls::pointer_cancelled);
                }
                // The retained picture may predate a frame with no rows.
                // A press on that backdrop stays outside on restoration.
                !has_room
                    || state.backdrop_only
                    || state.backdrop_press
                    || state.picture.as_ref().is_some_and(|picture| {
                        !self.bounds.contains(p)
                            || !picture.layout.reveal(state.motion.values().0).1.contains(p)
                    })
            });
            if back || outside {
                if controlled {
                    // A controlled popup still lays out its rows this pass.
                    // Back must not also activate the focused item.
                    if back {
                        ctx.input_mut(crate::menus::consume_confirmation);
                    }
                    dismiss_requested = true;
                } else {
                    host.close(ctx);
                    if back {
                        self.anchor.request_focus();
                    }
                }
            }
        } else if requested == Some(true) && !state.motion.open {
            Popup::open_id(ctx, id);
        } else if state.motion.open {
            host.close(ctx);
        }

        let mut response = None;
        if host.is_open(ctx) {
            host.keep_open(ctx);
            state.motion.update(now, true, preview, animate);
            state.backdrop_press = (state.backdrop_only || state.backdrop_press)
                && ctx
                    .read_response(id.with("dismiss"))
                    .is_some_and(|hit| hit.is_pointer_button_down_on());
            let defer = has_room && !was_visible && custom::defer_for_old_press(ctx, layer);
            if defer {
                state.releasing_press = ctx.input(|i| i.pointer.any_down());
            }
            state.backdrop_only = !has_room || defer;
            let mut measured = state.first_eight.take().filter(|_| limit_rows);
            if state.backdrop_only {
                // The frame can temporarily cover a whole local scaffold.
                // Keep its pointer barrier, but don't measure or focus rows.
                // Unlike Popup::show, this bare Ui has no Area covering the
                // press. The sheet below can promote its Area on pointer-down
                // even though the blocker won the hit. Keep the active popup
                // above it for the next drag, without promoting a covered one.
                if !was_open || (ctx.input(|i| i.pointer.any_pressed()) && host.takes_back(ctx)) {
                    ctx.move_to_top(layer);
                }
                ctx.set_transform_layer(layer, TSTransform::IDENTITY);
                host.release_focus(self.anchor, None, false);
                let blocker = Ui::new(
                    ctx.clone(),
                    layer.id.with("backdrop"),
                    egui::UiBuilder::new().layer_id(layer).max_rect(host.bounds),
                );
                crate::menus::block_popup_background(&blocker, id, host.bounds);
            } else if let Some((out, close)) =
                self.layout(host, &mut state, measured.map(|size| size.y), |ui| {
                    // Controlled menus still render on a dismissal request.
                    // A clipped row must not also consume the frame tap.
                    let _guard = corner_tap.then(|| isolate_input(ctx));
                    content(ui, &mut measured)
                })
            {
                response = Some(out);
                dismiss_requested |= close;
            }
            if dismiss_requested && !controlled {
                host.close(ctx);
            }
            state.first_eight = measured;
            host.consume_scroll(ctx);
        }
        let live = host.is_open(ctx);
        if was_visible != live
            && let Some(changed) = self.expansion.take()
        {
            changed(live);
        }
        if let Visibility::Bound(open) = &mut self.visibility {
            **open = live;
        }
        if live
            && dismiss_requested
            && let Some(dismiss) = self.dismiss.take()
        {
            dismiss();
            ctx.request_repaint();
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
            } else {
                release_inactive_area(ctx, layer);
            }
            if state.picture.is_none() && state.motion.finished() {
                return None;
            }
            host.release_focus(self.anchor, None, controlled && was_visible && allowed);
            if (was_open || response.is_some())
                && allowed
                && !external_close
                && let Some(dismiss) = self.dismiss.take()
            {
                dismiss();
            }
            state.motion.update(now, false, preview, animate);
        }
        if state.motion.finished() {
            if let Some(picture) = state.picture {
                ctx.data_mut(|d| d.remove::<egui::scroll_area::State>(picture.scroll));
            }
            if ctx.layer_transform_to_global(layer).is_some() {
                store_popup_with_input(ctx, key, None::<State>, [None; 2], Some(layer));
            }
            if let Some(finished) = self.finished {
                finished();
            }
            return response;
        }
        if self.window && self.bounds.is_positive() {
            crate::menus::request_window(ctx);
        }
        if has_room
            && !state.backdrop_only
            && response.is_none()
            && let Some(picture) = &mut state.picture
        {
            picture.rows.refresh(ctx);
        }
        state.paint(ctx, host, &self);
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
        host: Host,
        state: &mut State,
        row_height_limit: Option<f32>,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> Option<(InnerResponse<R>, bool)> {
        let ctx = &self.anchor.ctx;
        let Host { id, layer, .. } = host;
        let placement = MenuPlacement::for_popup(self.anchor, self.provider)
            .bounds(self.bounds)
            .align(self.align)
            .rtl(self.rtl)
            .margin_sides(self.margin.unwrap_or_else(|| self.align.margins()))
            .min_width(self.min_width)
            .max_height(self.max_height.unwrap_or(f32::INFINITY))
            .constrain_height_to_viewport(self.window);
        let anchor = placement.anchor();
        let popup = Popup::new(layer.id, ctx.clone(), anchor, self.anchor.layer_id);
        let constraints = placement.constraints();
        // ListPopupLayout resolves the host and its margins before
        // ListPopupColumn applies its intrinsic eight-child viewport.
        // Only an explicit overlay max_height may release those margins.
        let mut max = self
            .measured_size
            .map_or(constraints.max, |size| constraints.fit(size));
        let mut expected = self
            .measured_size
            .or_else(|| popup.get_expected_size())
            .unwrap_or(constraints.min);
        if let Some(height) = row_height_limit {
            max.y = height.clamp(constraints.min.y, max.y);
            expected.y = max.y;
        }
        // A dropdown keeps its focused row across host resizes. The row's
        // gained_focus hook won't run again when the viewport gets shorter.
        // Leave custom content and ordinary user scrolling in control.
        let shrank = self.measured_size.is_some()
            && state.picture.as_ref().is_some_and(|old| {
                self.bounds.height() < old.rows.host.height() && max.y < old.layout.rect.height()
            });
        // Only the previous measured position is provisional. Never run a
        // caller's provider with egui's estimated width or its sizing fallback.
        let layout = match (self.provider, state.custom_origin) {
            (Some(_), Some(previous)) => {
                let input = placement.primary_position(expected);
                MenuLayout::resolve(
                    anchor,
                    Rect::from_min_size(input.clamp(previous), input.size),
                )
            }
            _ => placement.primary(expected),
        };
        let progress = state.motion.values().0;
        let start = ctx.graphics_mut(|g| g.entry(layer).next_idx().0);
        let mut output = popup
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
                let backdrop = local * host.bounds;
                ui.set_clip_rect(backdrop);
                crate::menus::block_popup_background(ui, id, backdrop);
                // Scale the pointer coordinates with the drawing, and clip the
                // row hit rectangles to the same directional reveal band.
                ui.shrink_clip_rect(local * visible.intersect(self.bounds));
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
                    // Commit keyboard scrolls before the next pass measures hit targets.
                    .animated(ui.style().animation_time > 0.)
                    .id_salt(viewport_key(ctx, Id::new("miuix.list.scroll")))
                    .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
                    .max_height(max.y)
                    .min_scrolled_height(0.)
                    .show(ui, |ui| {
                        ui.set_min_width(constraints.min.x);
                        let mut builder = egui::UiBuilder::new();
                        if self.rtl {
                            builder = builder.ui_stack_info(crate::menus::direction_info(true));
                        }
                        if let Some(frame) = self.window_frame {
                            builder.ui_stack_info = frame.attach(builder.ui_stack_info);
                        }
                        let inner = ui
                            .scope_builder(self.corners.attach(builder), content)
                            .inner;
                        if shrank && ui.is_enabled() && !ui.will_parent_close() {
                            keep_popup_focus_visible(ui);
                        }
                        inner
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
        // Even an always-open egui Popup marks its response closed for any
        // Escape still pending for a later host. Only forward ui.close().
        output
            .response
            .flags
            .set(egui::response::Flags::CLOSE, close);
        let area = output.response.rect;
        let requested = self.provider.map(|provider| {
            placement
                .primary_position(area.size())
                .provided_origin(provider)
                .round_ui()
        });
        // egui registers row hits and the backdrop during layout. If the new
        // position moved, realign both in the same discard pass as resizing.
        // A single-pass host uses the next repaint instead.
        let moved =
            requested.is_some_and(|pos| pos != area.min) && state.custom_origin != requested;
        state.custom_origin = requested;
        if moved
            || (layout
                .rect
                .min
                .distance(area.min)
                .max(layout.rect.max.distance(area.max))
                * ctx.pixels_per_point()
                > 1.
                && state
                    .picture
                    .as_ref()
                    .is_none_or(|previous| previous.layout.rect != area))
        {
            // The first pass used the previous Area size to pick a side and
            // clip the rows. A resized open menu can now fit on the other side.
            if !close && (moved || (self.measured_size.is_none() && state.picture.is_some())) {
                ctx.request_discard("Realign resized list popup to its anchor");
            }
            if !ctx.will_discard() {
                ctx.request_repaint();
            }
        }
        let measured = MenuLayout::resolve(anchor, area);
        if measured.pivot != layout.pivot && !ctx.will_discard() {
            crate::input::transform::replay_ime(
                ctx,
                layer,
                layout.reveal(progress).0,
                measured.reveal(progress).0,
            );
        }
        let previous = state.picture.take().map(|p| p.rows);
        state.picture = Some(Picture {
            anchor,
            layout: measured,
            scroll,
            surface,
            dim,
            rows: RecordedRows::capture(ctx, layer, start, self.bounds, previous),
        });
        Some((
            InnerResponse {
                inner,
                response: output.response,
            },
            close,
        ))
    }
}

// No rows were registered in this pass, but egui still consults the last
// pass's Area for ScrollArea wheel routing. Keep it out of the way until
// the end of this pass, even after an immediate close from a live row.
fn release_inactive_area(ctx: &Context, layer: LayerId) {
    let old = ctx.memory(|m| {
        if m.areas().visible_last_frame(&layer) {
            m.area_rect(layer.id)
        } else {
            None
        }
    });
    if let Some(rect) = old {
        let screen = ctx.screen_rect();
        let dx = screen.right() - rect.left() + screen.width();
        ctx.set_transform_layer(layer, TSTransform::from_translation(vec2(dx, 0.)));
    } else if ctx.layer_transform_to_global(layer).is_some() {
        ctx.set_transform_layer(layer, TSTransform::IDENTITY);
    }
}

#[derive(Clone, Default)]
struct State {
    motion: Motion,
    picture: Option<Picture>,
    backdrop_only: bool,
    backdrop_press: bool,
    releasing_press: bool,
    first_eight: Option<Vec2>,
    custom_origin: Option<egui::Pos2>,
}

#[derive(Clone)]
struct Picture {
    anchor: Rect,
    layout: MenuLayout,
    scroll: Id,
    surface: Color32,
    dim: Color32,
    rows: RecordedRows,
}

impl Picture {
    fn reveal_exit(&self, popup: &ListPopup<'_>, progress: f32) -> (TSTransform, Rect) {
        // ListPopupLayout still observes its parent while the inert rows
        // fade. Scrolling can move the anchor without resizing the host.
        let anchor = MenuPlacement::for_popup(popup.anchor, popup.provider).anchor();
        if self.rows.host == popup.bounds && (popup.provider.is_some() || anchor == self.anchor) {
            return self.layout.reveal(progress);
        }
        let area = self.layout.rect;
        let fit = fit_recording(area.size(), popup.bounds.size());
        let size = area.size() * fit;
        let margins = popup.margin.unwrap_or_else(|| popup.align.margins());
        let min = if popup.provider.is_some() {
            // Keep the custom origin while fitting an inert recording. A
            // dismissing popup never invokes the application provider again.
            PopupPosition {
                anchor,
                bounds: popup.bounds,
                size,
                margins,
                align: popup.align,
                rtl: popup.rtl,
            }
            .clamp(area.min)
        } else {
            popup
                .align
                .position(anchor, popup.bounds, size, margins, popup.rtl)
        };
        let place = TSTransform::new(min.to_vec2() - area.min.to_vec2() * fit, fit);
        let layout = MenuLayout::resolve(anchor, Rect::from_min_size(min, size));
        let (reveal, visible) = layout.reveal(progress);
        (reveal * place, visible)
    }
}

impl State {
    fn paint(&self, ctx: &Context, host: Host, popup: &ListPopup<'_>) {
        let bounds = popup.bounds;
        let dim_bounds = if host.window { bounds } else { host.bounds };
        if !dim_bounds.is_positive() {
            return;
        }
        // Replay independently of the live hit-test transform. Only a native
        // WindowComponentHost clips the dim layer to the client rectangle.
        let layer = LayerId::new(host.layer.order, host.layer.id.with("list.picture"));
        ctx.set_sublayer(host.layer, layer);
        let (progress, alpha, dim_alpha) = self.motion.values();
        let mut painter = ctx.layer_painter(layer).with_clip_rect(dim_bounds);
        if popup.dim && dim_alpha > 0. {
            let dim = self.picture.as_ref().map_or_else(
                || {
                    Colors::installed_in(ctx)
                        .unwrap_or_else(|| Colors::fixed(ctx.style().visuals.dark_mode))
                        .window_dimming
                },
                |picture| picture.dim,
            );
            painter.rect_filled(dim_bounds, 0., dim.gamma_multiply(dim_alpha));
        }
        let Some(picture) = &self.picture else { return };
        if self.backdrop_only || !bounds.is_positive() || progress <= 0. || alpha <= 0. {
            return;
        }
        painter.shrink_clip_rect(bounds);
        let (transform, visible) = if self.motion.open {
            picture.layout.reveal(progress)
        } else {
            picture.reveal_exit(popup, progress)
        };
        let scale = transform.scaling;
        let filter = crate::menus::popup_filter(ctx);
        let start = painter.add(Shape::Noop);
        if filter.is_none() {
            painter.set_opacity(alpha);
        }
        // The compositor clips to the same path used by the surface.
        let path = popup.corners.points(visible, 16. * scale);
        if path.len() < 3 {
            return;
        }
        let clip = filter.as_ref().map(|_| path.clone());
        painter.add(Shape::convex_polygon(
            path,
            picture.surface,
            egui::Stroke::NONE,
        ));
        replay_rows(&painter, &picture.rows.shapes, visible, transform);
        if let (Some(filter), Some(clip)) = (filter, clip) {
            filter(&painter, start, &clip, alpha);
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
