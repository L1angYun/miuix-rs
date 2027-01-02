// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//
// Rust adaptation of the Apache-2.0 OverlayBottomSheet.kt, WindowBottomSheet.kt,
// BottomSheetContentLayout.kt, WindowComponentHost.kt and SheetMotion.kt.

//! Bottom-anchored modal sheets with a pinned header and a scrollable body.

use crate::{
    Colors, TextStyles,
    dialog::host::{Host, OverlayArea},
    geometry::{DEFAULT_EXTENSION, squircle_points_with_corners},
    nav::GestureVelocity,
};
use egui::emath::GuiRounding as _;
use egui::{
    Align, Align2, Color32, Context, CursorIcon, Id, LayerId, Layout, Modal, Order, Popup, Rect,
    ScrollArea, Sense, Shape, Ui, UiBuilder, Vec2, vec2,
};
use std::hash::Hash;

#[cfg(feature = "accesskit")]
mod accessibility;
mod focus;
mod header;
mod motion;
mod overlay;
use header::HeaderMotion;
pub(crate) use header::{header_material, material_info};
use motion::{Exit, Spring};
pub use overlay::BottomSheetLayerScope;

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
    /// Header and body bounds before viewport clipping, excluding any overscroll fill.
    pub rect: Option<Rect>,
    /// A drag requests dismissal when the panel clears the viewport. Clicks,
    /// Escape and `ui.close()` change the caller's flag immediately.
    pub dismiss_requested: bool,
    /// True once, when the sheet leaves the screen. Reopening cancels this event.
    pub finished: bool,
}

/// Geometry and current window tint for [BottomSheet::surface].
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct BottomSheetSurfaceScope {
    /// Bounds of this part in screen coordinates, before viewport clipping.
    pub rect: Rect,
    /// Top radius in points, fitted in split mode. Bottom corners are square.
    pub corner_radius: f32,
    /// Actual window tint, transparent when dimming is disabled.
    pub scrim_color: Color32,
    /// True only for the extra strip in [BottomSheet::surface_with_overscroll].
    pub is_overscroll: bool,
}

type Action<'a> = Box<dyn FnOnce(&mut Ui) + 'a>;

/// Custom sheets share the overlay host, measured size and gesture state.
pub(crate) struct SheetPaint {
    pub slot: egui::layers::ShapeIdx,
    /// One continuous surface including any upward stretch.
    pub rect: Rect,
    pub radius: f32,
    pub scrim: Color32,
}

pub(crate) trait SheetDecoration {
    fn panel(&self, ui: &mut Ui, surface: SheetPaint);
    fn header_backdrop(&self) -> Option<egui::TextureId>;
    fn header(
        &self,
        ui: &Ui,
        header: Rect,
        radius: f32,
        mask: f32,
        slots: [egui::layers::ShapeIdx; 3],
    );
}

pub(crate) fn sheet_background(colors: Colors) -> Color32 {
    let luminance = |color: Color32| {
        let [r, g, b, _] = egui::Rgba::from(color).to_rgba_unmultiplied();
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let dark = luminance(colors.background) < 0.5;
    if colors.is_dynamic() {
        if dark {
            colors.surface_variant
        } else {
            colors.surface
        }
    } else if dark {
        colors.background
    } else if luminance(colors.surface) < luminance(colors.surface_container) {
        colors.surface
    } else {
        colors.surface_container_high
    }
}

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
    window: bool,
    rtl: bool,
    window_frame: Option<crate::WindowComponentFrame>,
    host: Host,
    bounds: Rect,
    body_scroll_id: Option<Id>,
    scroll_bar_visibility: egui::scroll_area::ScrollBarVisibility,
    title: Option<&'a str>,
    start: Option<Action<'a>>,
    end: Option<Action<'a>>,
    below: Option<Action<'a>>,
    background: Option<Color32>,
    surface: Option<CustomSurface<'a>>,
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
    back: f32,
    insets: Vec2,
    ime_padding: bool,
    overlay_header: bool,
    scroll_offset: Option<f32>,
    layers: Option<Box<overlay::Layers<'a>>>,
}

/// Name used for the in-viewport surface in the Compose API.
pub type OverlayBottomSheet<'a> = BottomSheet<'a>;

impl<'a> BottomSheet<'a> {
    pub fn new(id: impl Hash) -> Self {
        Self {
            id: Id::new(("miuix_sheet", id)),
            window: false,
            rtl: false,
            window_frame: None,
            host: Host::Root,
            bounds: Rect::EVERYTHING,
            body_scroll_id: None,
            scroll_bar_visibility: Default::default(),
            title: None,
            start: None,
            end: None,
            below: None,
            background: None,
            surface: None,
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
            back: 0.,
            insets: Vec2::ZERO,
            ime_padding: true,
            overlay_header: false,
            scroll_offset: None,
            layers: None,
        }
    }

    pub fn title(mut self, title: &'a str) -> Self {
        self.title = Some(title);
        self
    }

    /// Request the host's dedicated popup surface while this sheet is visible,
    /// including the exit animation. See [crate::take_window_popup].
    pub fn window(mut self, enabled: bool) -> Self {
        self.window = enabled;
        self
    }

    /// Limit the sheet and its dim layer to the host's client area, in screen
    /// coordinates. A separate window still accepts dismissal taps in its
    /// frame padding. Defaults to the entire viewport.
    pub fn window_bounds(mut self, bounds: Rect) -> Self {
        self.bounds = bounds;
        self
    }

    /// Supply the client frame of a [Self::window] presentation. This
    /// overrides an inherited [crate::WindowComponentFrame]. Explicit
    /// [Self::window_bounds] may further restrict the visible area.
    /// Rounded corners clip the scrim, same-layer meshes, sheet drags and wheel input.
    /// Custom GPU callbacks and child hit tests still own their curved edges.
    pub fn window_frame(mut self, frame: crate::WindowComponentFrame) -> Self {
        self.window_frame = Some(frame);
        self
    }

    /// Use the viewport (default) or the nearest scaffold for [Self::show_in_ui].
    /// Context-only calls and native windows keep their viewport input barrier.
    pub fn render_in_root_scaffold(mut self, root: bool) -> Self {
        self.host = if root { Host::Root } else { Host::Nearest };
        self
    }

    pub(crate) fn in_owner(mut self, ui: &Ui) -> Self {
        // The detached modal cannot inherit its owner's layout or direction tag.
        self.rtl = crate::controls::reading_rtl(ui);
        if self.window && self.window_frame.is_none() {
            self.window_frame = crate::WindowComponentFrame::of(ui);
        }
        if !self.window
            && let Some(pane) = self.host.resolve(ui, &mut self.id)
        {
            self.bounds = self.bounds.intersect(pane);
            self.host = Host::Pane(self.bounds);
            // Only the part of the keyboard that overlaps this pane consumes
            // body height. The top constraint still uses the full window.
            let below = ui.ctx().screen_rect().bottom() - self.bounds.bottom();
            self.insets.y = (self.insets.y - below).max(0.);
        }
        self
    }

    /// Like [Self::show], optionally scoped to a nested scaffold. Keep the
    /// owner stable through exit. Explicit [Self::window_bounds] further
    /// restrict the pane. Without a scaffold this falls back to [Self::show].
    pub fn show_in_ui<R>(
        self,
        ui: &Ui,
        open: &mut bool,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> BottomSheetResponse<R> {
        self.in_owner(ui).show(ui.ctx(), open, content)
    }

    /// Like [Self::show_with_padding], inheriting the same owner, direction and
    /// local scaffold as [Self::show_in_ui].
    pub fn show_in_ui_with_padding<R>(
        self,
        ui: &Ui,
        open: &mut bool,
        content: impl FnOnce(&mut Ui, f32) -> R,
    ) -> BottomSheetResponse<R> {
        self.in_owner(ui).show_with_padding(ui.ctx(), open, content)
    }

    /// Keep a separate vertical scroll position for each page in one sheet.
    /// Changing the page key leaves the sheet's presentation and header intact.
    pub fn body_scroll_id(mut self, id: impl Hash) -> Self {
        self.body_scroll_id = Some(Id::new(id));
        self
    }

    /// Control the body's scroll bar without disabling wheel or drag scrolling.
    /// By default it appears only when the content overflows.
    pub fn scroll_bar_visibility(
        mut self,
        visibility: egui::scroll_area::ScrollBarVisibility,
    ) -> Self {
        self.scroll_bar_visibility = visibility;
        self
    }

    /// Visible body in local scroll coordinates, including the header inset
    /// when overlaid. Available to a body using [Self::body_scroll_id].
    pub fn body_viewport(ui: &Ui) -> Option<Rect> {
        ui.stack().iter().find_map(|s| {
            s.tags()
                .get_downcast::<Rect>("miuix.sheet.viewport")
                .copied()
        })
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

    /// Additional pinned content below the title and actions.
    pub fn header_bottom_content(mut self, content: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.below = Some(Box::new(content));
        self
    }

    /// Host-provided top safe area and bottom keyboard inset in logical points.
    pub fn window_insets(mut self, top: f32, bottom: f32) -> Self {
        self.insets = vec2(top, bottom).max(Vec2::ZERO);
        self
    }

    /// Apply automatic keyboard padding. The top safe area remains independent.
    pub fn default_window_insets_padding(mut self, enabled: bool) -> Self {
        self.ime_padding = enabled;
        self
    }

    /// Pass zero to cancel a predictive Back gesture. Set the open flag to
    /// false to commit an allowed dismissal.
    pub fn back_progress(mut self, fraction: f32) -> Self {
        if fraction.is_finite() {
            self.back = fraction.clamp(0., 1.);
        }
        self
    }

    /// Replace the background with a shape behind the header and body.
    /// Like Compose, paint one continuous rectangle per visible pass, even
    /// during an upward pull. The shape is clipped to `scope.rect` in screen
    /// coordinates. For a separate strip, see [Self::surface_with_overscroll].
    pub fn surface(mut self, paint: impl FnMut(BottomSheetSurfaceScope) -> Shape + 'a) -> Self {
        self.surface = Some(CustomSurface {
            paint: Box::new(paint),
            split_overscroll: false,
        });
        self
    }

    /// Like [Self::surface], but keep the body at its natural height and
    /// paint the exposed strip separately during an upward pull. Each shape
    /// is clipped to its own rectangle. Skip edge strokes on the strip,
    /// where `is_overscroll` is true and `corner_radius` is zero.
    pub fn surface_with_overscroll(
        mut self,
        paint: impl FnMut(BottomSheetSurfaceScope) -> Shape + 'a,
    ) -> Self {
        self.surface = Some(CustomSurface {
            paint: Box::new(paint),
            split_overscroll: true,
        });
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

    /// Horizontal gutter on each side. Like Compose, ignore the vertical
    /// component and use `window_insets` for the top safe area.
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
        self,
        ctx: &Context,
        open: &mut bool,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> BottomSheetResponse<R> {
        self.show_with(ctx, open, None, true, |ui, _| content(ui))
    }

    /// Let the body place its own top padding, as in Compose's
    /// `BottomSheetOverlayLayout`. The second argument is the measured height in
    /// points of the overlaid header, including its handle and pinned slots.
    /// It is zero for a stacked header. Inside margins still apply.
    ///
    /// [Self::show] inserts this space automatically. Use this variant to
    /// place the inset inside each page of a pager, or draw behind the header
    /// before laying out the first interactive item. Keep using the supplied
    /// scroll area so wheel, drag and focus handling stay with the sheet.
    ///
    /// ```
    /// use miuix::{BottomSheet, egui::Context};
    /// fn files(ctx: &Context, open: &mut bool) {
    ///     BottomSheet::new("files").overlay_header(true).title("Files")
    ///         .show_with_padding(ctx, open, |ui, top| {
    ///             ui.add_space(top + 8.);
    ///             ui.label("Downloads");
    ///         });
    /// }
    /// ```
    pub fn show_with_padding<R>(
        self,
        ctx: &Context,
        open: &mut bool,
        content: impl FnOnce(&mut Ui, f32) -> R,
    ) -> BottomSheetResponse<R> {
        self.show_with(ctx, open, None, false, content)
    }

    pub(crate) fn show_with<R>(
        mut self,
        ctx: &Context,
        open: &mut bool,
        decoration: Option<&dyn SheetDecoration>,
        insert_header_padding: bool,
        content: impl FnOnce(&mut Ui, f32) -> R,
    ) -> BottomSheetResponse<R> {
        let mut result = BottomSheetResponse {
            inner: None,
            rect: None,
            dismiss_requested: false,
            finished: false,
        };
        // Viewports share widget storage. A hidden copy of this sheet in
        // another window must not finish the active session or its drag.
        // Host::resolve already scoped the id for a local scaffold.
        if self.host.pane().is_none() {
            self.id = crate::list_popup::viewport_key(ctx, self.id);
        }
        let key = self.id.with("motion");
        let layer = LayerId::new(Order::Foreground, self.id);
        // Do not create a state entry until the caller opens the sheet.
        let (previous, was_modal) = ctx.memory(|m| {
            (
                m.data.get_temp::<State>(key),
                m.top_modal_layer() == Some(layer),
            )
        });
        if previous.is_none() {
            // On an immediate reopen, let sheet_opener capture the returned
            // focus before the end-of-pass callback would restore it.
            if was_modal {
                focus::resume(ctx, layer);
            }
            if !*open {
                return result;
            }
        }
        let window = ctx.screen_rect();
        let client_frame = self.window_frame.filter(|_| self.window);
        let screen = client_frame
            .map_or(window, |f| f.bounds(window))
            .intersect(self.bounds);
        let pane = self.host.pane();
        // The visible client can be finite even when the viewport is not.
        // The slide distance and the modal hit area still use the full window.
        if !screen.is_positive() || !window.size().is_finite() {
            if *open && let Some(state) = previous {
                // A temporarily clipped pane is still mounted.
                self.release_drag(ctx, &state);
                self.watch_session(ctx, key, &state);
            }
            if pane.is_some()
                && *open
                && let Some(mut state) = previous
            {
                self.host.release_sheet(ctx, layer, None);
                if state.drag.take().is_some() {
                    ctx.data_mut(|data| {
                        data.remove::<GestureVelocity>(self.id.with("handle"));
                        data.insert_temp(key, state);
                    });
                }
            }
            if !*open && let Some(state) = previous {
                if let Some(target) = self.clear_session(ctx, key, &state) {
                    restore_focus(ctx, layer, target);
                }
                result.finished = true;
            }
            return result;
        }
        if pane.is_some() {
            Host::register_sheet(ctx, layer, true);
        }
        let keyboard = if self.ime_padding {
            self.insets.y.min((screen.height() - 1.).max(0.))
        } else {
            0.
        };
        let window_h = (screen.height() - keyboard).max(1.);
        // The host supplies the layout constraints. The slide distance and
        // system top inset still refer to the full window.
        let viewport = window.height().max(1.);
        let max_h = window_h.min(viewport - self.insets.x).max(1.);
        let animate = ctx.style().animation_time > 0.;
        let mut state = previous.unwrap_or_else(|| {
            let mut state = State::new(viewport);
            state.previous_focus = self.host.sheet_opener(ctx, layer);
            state
        });
        if *open && state.phase == Phase::Closing {
            state.begin(Phase::Opening);
        } else if !*open && state.phase != Phase::Closing {
            self.release_drag(ctx, &state);
            state.close(self.dismissible);
        }
        // A keyboard or a resized host changes the constraint independently
        // of the rows. Their full height predicts the new viewport even when
        // the previous frame had to scroll. No second layout on every IME step.
        let predicted = state.content_height.min(max_h);
        let travel = if self.motion == SheetMotion::Glass {
            if self.insets.y == 0. && !state.overscrolling() {
                predicted
            } else {
                state.natural_height.unwrap_or(viewport)
            }
        } else {
            viewport
        };
        state.resize_entry(travel);
        // WindowComponentHost clips input and paint to the same contour.
        // Additional rectangular bounds must not move its corner centers.
        let path = client_frame
            .filter(|f| f.top_corner_radius > 0. || f.bottom_corner_radius > 0.)
            .map(|f| f.outline(window));
        let mask = path
            .as_deref()
            .map(crate::material::clip::PreparedClip::new);
        let handle_id = self.id.with("handle");
        let body_id = self.id.with("body");
        let mut corner_tap = false;
        // Match the preview owner across sizing passes and manual begin/end.
        let frame = crate::dismiss::OverlayClock::frame(ctx);
        // A click-only child may never start a drag. The press origin has
        // already been cleared on a same-pass release, so use the down event.
        if state.frame != frame
            && let Some(clip) = &mask
            && let Some(origin) = ctx.input(|i| {
                if !i.pointer.primary_pressed() {
                    return None;
                }
                i.events.iter().rev().find_map(|e| match e {
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        ..
                    } => Some(*pos),
                    _ => None,
                })
            })
        {
            state.corner_press = !clip.contains(origin);
        }
        // egui can give the clipped part of a rectangular row its click.
        // Use the same mask as the mesh, and leave higher layers alone.
        let clipped_hit = mask.as_ref().is_some_and(|clip| {
            ctx.input(|i| {
                i.pointer.button_clicked(egui::PointerButton::Primary)
                    && i.pointer.interact_pos().is_some_and(|p| {
                        screen.contains(p) && (state.corner_press || !clip.contains(p))
                    })
            }) && ctx
                .interaction_snapshot(|s| s.clicked)
                .and_then(|id| ctx.read_response(id))
                .is_some_and(|hit| hit.layer_id == layer)
        });
        if state.frame != frame {
            state.frame = frame;
            state.body_offset = None;
            let blocked = ctx.memory(|m| m.top_modal_layer().is_some_and(|top| top != layer))
                || Popup::is_any_open(ctx)
                || (state.drag.is_some() && self.host.sheet_covered(ctx, layer));
            if let Some(clip) = mask.as_ref().filter(|_| *open && !blocked) {
                corner_tap = state.frame_input(ctx, handle_id, body_id, clip, clipped_hit);
            } else {
                state.corner_press = false;
            }
            if blocked && let Some(drag) = state.drag.take() {
                if drag.body {
                    state.body_offset = Some(state.scroll_y);
                }
                self.release_drag(ctx, &state);
            }
            if *open
                && !blocked
                && state.phase != Phase::Fling
                && self.back > 0.
                && (pane.is_none() || Host::owns_back(ctx, layer))
                // A popup may already have handled and committed this
                // preview earlier in the same layout pass.
                && crate::menus::host::claim_preview(ctx, layer, self.back) > 0.
            {
                if state.phase != Phase::Back {
                    state.begin_interaction(Phase::Back);
                }
                state.y = self.back * state.height() * if self.dismissible { 1. } else { 0.1 };
                state.velocity = 0.;
                state.back_from = state.y;
                state.back_dim_from = if self.dismissible { self.back } else { 0. };
            } else if state.phase == Phase::Back {
                state.begin(Phase::BackCancel);
            } else if *open
                && !blocked
                && !state.corner_press
                && state.gesture(ctx, handle_id, body_id, self.dismissible, self.nested)
            {
                state.begin(Phase::Fling);
            }
            let dt = ctx.input(|i| state.frame_delta(i, previous.map(|s| s.phase)));
            // Travel to the full viewport, even when IME padding temporarily
            // makes the visible body shorter than its natural height.
            state.advance(dt, viewport, self.motion, animate);
        }
        if state.phase.closing() && (!animate || state.exit_complete(viewport)) {
            if state.phase == Phase::Fling {
                result.dismiss_requested = true;
                *open = false;
            }
            if let Some(target) = self.clear_session(ctx, key, &state) {
                restore_focus(ctx, layer, target);
            }
            result.finished = true;
            return result;
        }
        if self.window {
            crate::menus::request_window(ctx);
        }
        // Compose centers the widthIn box on whole pixels before applying
        // horizontal padding. A single spare pixel goes to the leading gap.
        let density = ctx.pixels_per_point();
        let outer_width = screen.width().min(self.max_width.round_to_pixels(density));
        let width = (outer_width - 2. * self.outside.x.round_to_pixels(density)).max(1.);
        let left = crate::navigation::centered(screen.width() - outer_width, density)
            + (outer_width - width) * 0.5;
        // BottomSheetContentLayout rounds the combined slide and drag only
        // for placement. Keep fractional progress for velocity and dimming.
        let offset = state
            .placement_y()
            .round_to_pixels(density)
            .max(predicted - window_h);
        let dim = if self.dim_enabled {
            self.dim
                .unwrap_or_else(|| {
                    Colors::installed_in(ctx)
                        .unwrap_or_else(|| Colors::fixed(ctx.style().visuals.dark_mode))
                        .window_dimming
                })
                .gamma_multiply(state.opacity(self.dismissible))
        } else {
            Color32::TRANSPARENT
        };
        let mut header_resized = false;
        // Only a framed viewport modal keeps a wider input barrier than
        // its visible scrim. Local overlays anchor and hit-test in the pane.
        let framed = pane.is_none() && (screen != window || mask.is_some());
        let backdrop = if framed { Color32::TRANSPARENT } else { dim };
        // A nested pane may unregister on Back during the content callback.
        // Its scrim still covered this release, even if we now own Back.
        let covered_click = pane.is_some()
            && ctx.input(|i| i.pointer.any_click())
            && self.host.sheet_covered(ctx, layer);
        // A bottom anchor uses the previous Area height, which leaves a gap
        // above the keyboard when it opens and clips the sheet when it closes.
        let area = Modal::default_area(self.id)
            .anchor(
                Align2::LEFT_TOP,
                (screen.min - pane.unwrap_or(window).min)
                    + vec2(left, window_h - predicted + offset),
            )
            .constrain(false)
            .fade_in(false)
            .default_size(vec2(width, max_h));
        let modal = crate::dialog::with_modal_parent(ctx, layer, pane.is_none(), || {
            area.show_overlay(ctx, pane, backdrop, |ui| {
                let _guard = clipped_hit.then(|| crate::list_popup::isolate_input(ctx));
                if framed {
                    ui.shrink_clip_rect(screen);
                    if dim.a() > 0 {
                        if let Some(path) = path {
                            ui.painter()
                                .add(Shape::convex_polygon(path, dim, egui::Stroke::NONE));
                        } else {
                            ui.painter().rect_filled(screen, 0., dim);
                        }
                    }
                }
                let mut clip = ui.clip_rect();
                clip.max.y = clip.bottom().min(screen.bottom() - keyboard);
                ui.set_clip_rect(clip);
                // A short sheet can travel the full window height, and the
                // IME can cover it before its exit completes. Keep measuring
                // and returning content without painting outside the viewport.
                if state.drag.is_none() && ui.max_rect().top() >= clip.bottom() {
                    ui.set_invisible();
                }
                // A released sheet can still be caught until it clears the viewport.
                // Only a committed close should disable handle and nested input.
                let closing = state.phase == Phase::Closing;
                // A slide out does not switch the content to disabled colors.
                // Both header layouts share this paint scope with the body.
                let mut paint = crate::nav::page_stack_info(ui, !closing);
                if let Some(frame) = client_frame {
                    paint = frame.attach(paint);
                }
                if closing {
                    ui.visuals_mut().disabled_alpha = 1.;
                    ui.disable();
                }
                let p = Colors::of(ui);
                let overlay = self.overlay_header;
                ui.set_width(width);
                ui.set_max_height(max_h);
                let shape = ui.is_visible().then(|| ui.painter().add(Shape::Noop));
                let split = self.surface.as_ref().is_some_and(|s| s.split_overscroll);
                let tail_slot = (shape.is_some() && split && offset < 0.)
                    .then(|| ui.painter().add(Shape::Noop));
                let mut layers = self.layers.take().filter(|_| overlay && shape.is_some());
                let x = self.inside.x.min((width - 1.) * 0.5);
                let bottom = self.inside.y.min((max_h - 24.).max(0.));
                let bounds = ui.available_rect_before_wrap().shrink2(vec2(x, 0.));
                // Mirror content, keeping the pixel-aligned panel and IME
                // anchor in physical screen coordinates.
                let mut column = ui.new_child(
                    UiBuilder::new()
                        .max_rect(bounds)
                        .layout(Layout::top_down(if self.rtl {
                            Align::Max
                        } else {
                            Align::Min
                        }))
                        .ui_stack_info(paint),
                );
                column.set_width(bounds.width());
                let mut title_row = None;
                if let Some(layers) = &mut layers {
                    let mut panel_height = predicted;
                    if layers.has_ui() {
                        // Compose measures the header before subcomposing either
                        // background. Reuse the wrapped galley for the real row
                        // without calling the user's actions or content twice.
                        title_row = self.title_row(&column, p, decoration.is_some());
                        let native = crate::typography::uses_platform_metrics(&column);
                        let dp = |v: f32| {
                            if native {
                                v.round_to_pixels(density).round_ui()
                            } else {
                                v
                            }
                        };
                        let mut inset = dp(24.);
                        if let Some(row) = &title_row {
                            inset += dp(6.) + row.height.round_ui() + dp(12.);
                        }
                        if self.below.is_some() {
                            inset += state.header_extra;
                        }
                        let inset = inset.min(max_h);
                        let delta = inset - state.header_h;
                        if delta.abs() > 0.1 {
                            state.header_h = inset;
                            if insert_header_padding {
                                panel_height = (state.content_height + delta).max(1.).min(max_h);
                            }
                            // A different bottom anchor needs the normal second
                            // layout. Do not run interactive slots on both passes.
                            if (!insert_header_padding
                                || (panel_height - predicted).abs() > 0.5 / density)
                                && !ctx.input(|i| {
                                    i.pointer.any_click()
                                        || crate::nav::pending_discrete_back(i).is_some()
                                })
                            {
                                if !ctx.will_discard() {
                                    ctx.request_discard("Align sheet after header reflow");
                                }
                                if ctx.will_discard() {
                                    layers.skip_ui();
                                }
                            }
                        }
                    }
                    layers.after_background(ui, &column, |ui| {
                        let mut panel =
                            Rect::from_min_size(ui.min_rect().min, vec2(width, panel_height));
                        if offset < 0. {
                            panel.max.y = panel.bottom().max(screen.bottom() - keyboard);
                        }
                        BottomSheetLayerScope::new(
                            panel,
                            state.header_h,
                            self.scroll_offset.unwrap_or(state.scroll_y),
                            self.radius,
                        )
                    });
                }
                let has_slots = self.start.is_some() || self.end.is_some() || self.below.is_some();
                let header_builder = |alpha| {
                    let builder = UiBuilder::new().id_salt("header").max_rect(bounds);
                    if let Some(sheet) = decoration.filter(|_| has_slots) {
                        builder.ui_stack_info(material_info(alpha, sheet.header_backdrop()))
                    } else {
                        builder
                    }
                };
                if !overlay {
                    if decoration.is_some() && has_slots {
                        // Scope the resting material to all three header slots.
                        // The body must remain a sibling with its normal ink.
                        let mut header = column.new_child(header_builder(0.));
                        state.header_extra =
                            self.header(&mut header, handle_id, p, &mut state.header, true, None);
                        column.add_space(header.min_rect().height());
                    } else {
                        state.header_extra =
                            self.header(&mut column, handle_id, p, &mut state.header, false, None);
                    }
                    state.header.reset_overlay();
                    // Switching to an overlay can reuse this measurement.
                    state.header_h = column.min_rect().height().min(max_h);
                }
                let available = column.available_rect_before_wrap();
                let height = (available.height() - bottom).max(1.);
                if self.nested && (self.dismissible || state.drag_y() > 0.) {
                    // Register first so the body's own controls have priority.
                    // Gesture targets without keyboard actions must not take Tab.
                    column.interact(available, body_id, Sense::DRAG);
                }
                let area = ScrollArea::vertical()
                    .scroll_bar_visibility(self.scroll_bar_visibility)
                    .max_height(height)
                    .min_scrolled_height(1.)
                    .auto_shrink([false, true]);
                let mut area = if let Some(page) = self.body_scroll_id {
                    area.id_salt(("content", page))
                } else {
                    area.id_salt("content")
                };
                if let Some(offset) = state.body_offset {
                    // The sheet consumed part of this pointer delta. Forward
                    // only the remainder and avoid a second drag or fling.
                    if let Some(id) = state.scroll_drag() {
                        column.interact(available, id, Sense::drag());
                    }
                    area = area.vertical_scroll_offset(offset);
                }
                let area = area.scroll_source(egui::scroll_area::ScrollSource {
                    drag: state.body_offset.is_none(),
                    mouse_wheel: mask.as_ref().is_none_or(|clip| {
                        ctx.input(|i| {
                            i.smooth_scroll_delta == Vec2::ZERO
                                || i.pointer.hover_pos().is_none_or(|p| clip.contains(p))
                        })
                    }),
                    ..egui::scroll_area::ScrollSource::ALL
                });
                let scroll = area.show_viewport(&mut column, |ui, viewport| {
                    let covered_top = if overlay { state.header_h } else { 0. };
                    if overlay && insert_header_padding {
                        // The header inset scrolls away with the first item.
                        ui.add_space(covered_top);
                    }
                    let draw = |ui: &mut Ui| content(ui, covered_top);
                    let result = if let Some(page) = self.body_scroll_id {
                        let info = egui::UiStackInfo::default()
                            .with_tag_value("miuix.sheet.viewport", viewport);
                        ui.scope_builder(UiBuilder::new().id_salt(page).ui_stack_info(info), draw)
                            .inner
                    } else {
                        draw(ui)
                    };
                    crate::dialog::reveal_new_focus(ui, covered_top);
                    result
                });
                state.scroll_y = scroll.state.offset.y;
                state.scroll_area = Some(scroll.id);
                if self.body_scroll_id.is_none() {
                    // Keep ownership across page changes, even if the caller
                    // supplies another key on the frame that hides the sheet.
                    state.default_scroll = Some(scroll.id);
                }
                let overflow = (scroll.content_size.y - scroll.inner_rect.height()).max(0.);
                let mut full_height = column.min_rect().height() + bottom + overflow;
                let scroll_offset = self.scroll_offset.unwrap_or(state.scroll_y);
                if overlay {
                    // Paint over the body and shield it from clicks through the header.
                    // Keep callbacks and meshes with different textures out of
                    // the same Shape::Vec for egui's parallel tessellator.
                    if let Some(layers) = &mut layers {
                        layers.before_header(ui, &column, |ui| {
                            let height = full_height.max(state.header_h).max(1.).min(max_h);
                            BottomSheetLayerScope::new(
                                Rect::from_min_size(ui.min_rect().min, vec2(width, height)),
                                state.header_h,
                                scroll_offset,
                                self.radius,
                            )
                        });
                    }
                    let (mask, alpha) = if decoration.is_some() {
                        state
                            .header
                            .overlay(ui, scroll_offset * ui.pixels_per_point() > 0.5)
                    } else {
                        (0., 0.)
                    };
                    let slots = (mask > 0.001 && ui.is_visible())
                        .then(|| std::array::from_fn(|_| ui.painter().add(Shape::Noop)));
                    let mut header =
                        column.new_child(header_builder(alpha).sense(Sense::CLICK | Sense::DRAG));
                    state.header_extra = self.header(
                        &mut header,
                        handle_id,
                        p,
                        &mut state.header,
                        decoration.is_some(),
                        title_row,
                    );
                    let measured = header.min_rect().height().min(max_h);
                    if (measured - state.header_h).abs() > 0.1 {
                        // Only automatic padding necessarily adds the entire
                        // header. A pager can absorb it inside a fixed height.
                        if insert_header_padding {
                            full_height += measured - state.header_h;
                        }
                        state.header_h = measured;
                        header_resized = true;
                    }
                    full_height = full_height.max(measured);
                    ui.set_height(full_height.min(max_h));
                    if let (Some(panel), Some(slots)) = (decoration, slots) {
                        let band = Rect::from_min_size(ui.min_rect().min, vec2(width, measured));
                        panel.header(ui, band, self.radius, mask, slots);
                    }
                }
                state.content_height = full_height.max(1.);
                let h = state.content_height.min(max_h);
                ui.set_height(h);
                let Some(shape) = shape else {
                    return scroll.inner;
                };
                let mut surface = ui.min_rect();
                let bottom = screen.bottom() - keyboard;
                let tail = (offset < 0. && surface.bottom() < bottom).then(|| {
                    // Compose adds the overscroll extension to the sheet's
                    // hit area. Don't let clicks on that visible strip reach
                    // the scrim or inflate the cached natural measurement.
                    let tail = Rect::from_x_y_ranges(surface.x_range(), surface.bottom()..=bottom);
                    ui.interact(tail, self.id.with("overscroll"), Sense::click_and_drag());
                    // Both Compose layouts use the extended size for the
                    // background and foreground. Keep the body at its own height.
                    if !split {
                        surface.max.y = bottom;
                    }
                    tail
                });
                if let Some(decoration) = decoration {
                    decoration.panel(
                        ui,
                        SheetPaint {
                            slot: shape,
                            rect: surface,
                            radius: self.radius,
                            scrim: dim,
                        },
                    );
                } else if let Some(custom) = &mut self.surface {
                    let paint = &mut custom.paint;
                    if ui.is_rect_visible(surface) {
                        ui.painter_at(surface).set(
                            shape,
                            paint(BottomSheetSurfaceScope {
                                rect: surface,
                                corner_radius: if split {
                                    self.radius.min(width * 0.5).min(h)
                                } else {
                                    self.radius
                                },
                                scrim_color: dim,
                                is_overscroll: false,
                            }),
                        );
                    }
                    if let Some((slot, rect)) = tail_slot.zip(tail)
                        && ui.is_rect_visible(rect)
                    {
                        ui.painter_at(rect).set(
                            slot,
                            paint(BottomSheetSurfaceScope {
                                rect,
                                corner_radius: 0.,
                                scrim_color: dim,
                                is_overscroll: true,
                            }),
                        );
                    }
                } else if ui.is_rect_visible(surface) {
                    let bg = self.background.unwrap_or_else(|| sheet_background(p));
                    let path = squircle_points_with_corners(
                        surface,
                        [self.radius, self.radius, 0., 0.],
                        DEFAULT_EXTENSION,
                    );
                    if path.len() >= 3 {
                        ui.painter()
                            .set(shape, Shape::convex_polygon(path, bg, egui::Stroke::NONE));
                    }
                }
                if let Some(layers) = layers {
                    let body = ui.min_rect();
                    let panel = BottomSheetSurfaceScope {
                        rect: tail.map_or(body, |strip| body.union(strip)),
                        corner_radius: self.radius,
                        scrim_color: dim,
                        is_overscroll: false,
                    };
                    layers.paint(ui, panel, body, state.header_h, scroll_offset);
                }
                if let Some(mask) = &mask {
                    mask.children(ui, shape, screen);
                }
                scroll.inner
            })
        });
        let rect = modal.response.rect;
        let previous_height = state.height();
        state.measured = rect.height().max(1.);
        // Changing the IME inset or stretching past the top does not redefine
        // the distance used for predictive back, dimming and drag dismissal.
        if self.insets.y == 0. && !state.overscrolling() {
            state.natural_height = Some(state.measured);
        }
        let tolerance = 0.5 / ctx.pixels_per_point();
        let mut resized = (state.measured - predicted).abs() > tolerance;
        if state.phase == Phase::Back && state.height() != previous_height {
            // Extra sizing passes may no longer carry the preview event.
            // Rescale only the displacement accepted alongside the scrim.
            let y = state.y / previous_height * state.height();
            resized |= (y - state.y).abs() > tolerance;
            state.y = y;
            state.back_from = y;
        }
        // Own Back while locked or exiting as well. An inner popup gets
        // first refusal, including the click that closes it.
        let unobstructed = !modal.any_popup_open && !Popup::is_any_open(ctx);
        let top = modal.is_top_modal && unobstructed;
        let back =
            top && ctx.current_pass_index() == 0 && ctx.input_mut(crate::nav::take_discrete_back);
        let outside = modal.backdrop_response.clicked()
            && modal
                .backdrop_response
                .interact_pointer_pos()
                .is_none_or(|pos| {
                    if !screen.contains(pos)
                        || mask.as_ref().is_some_and(|clip| !clip.contains(pos))
                    {
                        return self.window;
                    }
                    // The Compose tap consumer wraps both outsideMargin and
                    // imePadding. Their transparent strips belong to the sheet.
                    pos.y < rect.top() || (pos.x - rect.center().x).abs() > outer_width * 0.5
                });
        // A sibling pane may own Back. A nested overlay covering this
        // pointer, however, invalidates a press on the parent scrim.
        let dismiss_tap = (outside || corner_tap)
            && !covered_click
            && unobstructed
            && (top || (pane.is_some() && !self.host.sheet_covered(ctx, layer)));
        let dismiss = *open
            && !state.phase.closing()
            && (modal.response.should_close() || (self.dismissible && (dismiss_tap || back)));
        #[cfg(feature = "accesskit")]
        let dismiss = self.accessible_dismiss(
            ctx,
            &mut state,
            previous.as_ref(),
            rect.intersect(screen),
            unobstructed && *open,
            dismiss,
        );
        #[cfg(feature = "accesskit")]
        if dismiss {
            *open = false;
            result.dismiss_requested = true;
            self.release_drag(ctx, &state);
            state.close(self.dismissible);
        }
        result.rect = Some(rect);
        result.inner = Some(modal.inner);
        if !*open && !animate {
            result.finished = true;
            if let Some(target) = self.clear_session(ctx, key, &state) {
                focus::defer(ctx, layer, target);
            }
            ctx.request_repaint();
        } else {
            // Text reflow and changing content require the new anchor and hit
            // map before presentation. Preserve dismissal events on this pass.
            if resized || header_resized {
                if !result.dismiss_requested && !ctx.will_discard() {
                    ctx.request_discard("Align sheet to measured body and header");
                }
                if !ctx.will_discard() {
                    ctx.request_repaint();
                }
            }
            if state.moving() {
                ctx.request_repaint();
            }
            // Overwrite the existing box while animating or dragging.
            ctx.data_mut(|d| {
                if state.drag.is_none() && previous.as_ref().is_some_and(|s| s.drag.is_some()) {
                    d.remove::<GestureVelocity>(handle_id);
                }
                *d.get_temp_mut_or(key, state) = state;
            });
            self.watch_session(ctx, key, &state);
        }
        result
    }

    fn watch_session(&self, ctx: &Context, key: Id, state: &State) {
        // Keep the in-place animation slot above. A removed route or viewport
        // cannot call clear_session, so register only its transient resources.
        crate::list_popup::store_popup_with_input::<State>(
            ctx,
            key,
            None,
            [state.default_scroll, None],
            None,
        );
        if state.drag.is_some() {
            crate::list_popup::store_popup_with_input::<GestureVelocity>(
                ctx,
                self.id.with("handle"),
                None,
                [None; 2],
                None,
            );
        }
    }

    // egui keeps the pointer capture even if the widget is removed. A drag
    // handed off to the list can outlive State::drag and resume on reopen.
    fn release_drag(&self, ctx: &Context, state: &State) {
        if ctx.dragged_id().is_some_and(|id| {
            id == self.id.with("handle")
                || id == self.id.with("body")
                || Some(id) == state.scroll_drag()
        }) {
            ctx.stop_dragging();
        }
    }

    // Only viewport modals must wait for egui's focus barrier to clear.
    fn clear_session(&self, ctx: &Context, key: Id, state: &State) -> Option<Id> {
        self.release_drag(ctx, state);
        ctx.data_mut(|d| {
            d.remove::<State>(key);
            d.remove::<GestureVelocity>(self.id.with("handle"));
            // The default body belongs to the dismissed content. Explicit
            // pager keys keep their caller-owned scroll positions on reopen.
            if let Some(id) = state.default_scroll {
                d.remove::<egui::scroll_area::State>(id);
            }
        });
        let layer = LayerId::new(Order::Foreground, self.id);
        if self.host.pane().is_some() {
            self.host.release_sheet(ctx, layer, state.previous_focus);
            None
        } else {
            // An unmounted editor must lose focus even without an opener.
            if let Some(id) = ctx.memory(|m| m.focused())
                && ctx.read_response(id).is_some_and(|r| r.layer_id == layer)
            {
                ctx.memory_mut(|m| m.surrender_focus(id));
            }
            state.previous_focus
        }
    }

    fn header(
        &mut self,
        ui: &mut Ui,
        id: Id,
        p: Colors,
        motion: &mut HeaderMotion,
        glass: bool,
        title_row: Option<TitleRow>,
    ) -> f32 {
        let spacing = ui.spacing().item_spacing.y;
        ui.spacing_mut().item_spacing.y = 0.;
        self.title_and_handle(ui, id, p, motion, glass, title_row);
        ui.spacing_mut().item_spacing.y = spacing;
        if let Some(content) = self.below.take() {
            let before = ui.min_rect().height();
            content(ui);
            return ui.min_rect().height() - before;
        }
        0.
    }

    fn title_and_handle(
        &mut self,
        ui: &mut Ui,
        id: Id,
        p: Colors,
        motion: &mut HeaderMotion,
        glass: bool,
        title_row: Option<TitleRow>,
    ) {
        use crate::navigation::centered;

        // Compose measures each strip, action and padding separately. A fractional
        // title inset also changes the first baseline below the pinned header.
        let native = crate::typography::uses_platform_metrics(ui);
        let density = ui.pixels_per_point();
        let pixels = |dp: f32| (dp * density).round() / density;
        let dp = |value| if native { pixels(value) } else { value };
        let align = |rect: Rect, size: Vec2| {
            if native {
                let spare = rect.size() - size;
                rect.min + vec2(centered(spare.x, density), centered(spare.y, density))
            } else {
                Align2::CENTER_CENTER.align_size_within_rect(size, rect).min
            }
        };
        let (_, strip) = ui.allocate_space(vec2(ui.available_width(), dp(24.)));
        #[cfg(not(feature = "accesskit"))]
        let sense = Sense::DRAG;
        #[cfg(feature = "accesskit")]
        let sense = accessibility::handle_sense(ui, id, strip, self.dismissible);
        let handle = ui
            .interact(strip, id, sense)
            .on_hover_cursor(CursorIcon::PointingHand);
        let held = handle.is_pointer_button_down_on();
        let t = motion.press(ui, held);
        let size = vec2(pixels(45. + 10. * t).min(strip.width()), pixels(4.));
        let mut origin = align(strip, size);
        if native {
            // egui layout rounds the strip to its point grid. Place the
            // handle on the physical pixel grid before applying scaleY.
            origin = origin.round_to_pixels(density);
        }
        let color = self.handle.unwrap_or(p.on_surface_variant_summary);
        header::paint_handle(
            ui,
            Rect::from_min_size(origin, size),
            t,
            color
                .to_opaque()
                .gamma_multiply(if held { 0.35 } else { 0.2 }),
            native,
        );
        let Some(TitleRow {
            style,
            standalone,
            height,
        }) = title_row.or_else(|| self.title_row(ui, p, glass))
        else {
            return;
        };
        ui.add_space(dp(6.));
        let (_, row) = ui.allocate_space(vec2(ui.available_width(), height));
        let mut inset = 0.0_f32;
        for (end, action) in [(false, self.start.take()), (true, self.end.take())] {
            if let Some(action) = action {
                // CenterStart and CenterEnd swap physical sides in RTL. Keep
                // each action's identity and reading direction independent of packing.
                let layout = if end != self.rtl {
                    Layout::right_to_left(Align::Center)
                } else {
                    Layout::left_to_right(Align::Center)
                };
                let mut slot = ui.new_child(
                    UiBuilder::new()
                        .id_salt(end)
                        .max_rect(row)
                        .ui_stack_info(crate::menus::direction_info(self.rtl))
                        .layout(layout),
                );
                action(&mut slot);
                inset = inset.max(slot.min_size().x + dp(6.));
            }
        }
        if let Some(title) = self.title {
            let text_rect = row.shrink2(vec2(inset, 0.));
            if text_rect.is_positive() && ui.is_rect_visible(text_rect) {
                let text = standalone.unwrap_or_else(|| {
                    let mut job = style.layout_job(ui, title, p.on_surface, text_rect.width());
                    job.wrap = egui::text::TextWrapping::truncate_at_width(text_rect.width());
                    if native {
                        job.halign = Align::Center;
                    }
                    ui.painter().layout_job(job)
                });
                let offset = style.galley_offset(ui, &text);
                let painter = ui.painter_at(text_rect);
                if text.job.halign == Align::Center {
                    // TitleAndActionsRow centers an integer-pixel Text box,
                    // then TextAlign.Center centers the fractional run inside it.
                    let width = if text.elided
                        || text.rows.windows(2).any(|rows| !rows[0].ends_with_newline)
                    {
                        text_rect.width()
                    } else {
                        style
                            .single_line_width(ui, title)
                            .unwrap_or_else(|| text.size().x)
                            .min(text_rect.width())
                    };
                    let size = vec2(width, text.size().y);
                    let center = align(row, size) + size * 0.5 + offset;
                    crate::typography::paint_centered_galley(&painter, center, text, p.on_surface);
                } else {
                    let at = align(text_rect, text.size()) + offset;
                    crate::typography::paint_galley(&painter, at, text, p.on_surface);
                }
            }
        }
        ui.add_space(dp(12.));
    }

    fn title_row(&self, ui: &Ui, p: Colors, glass: bool) -> Option<TitleRow> {
        if self.title.is_none() && self.start.is_none() && self.end.is_none() {
            return None;
        }
        // TitleAndActionsRow supplies title4's size and Medium weight.
        // The remaining text properties come from the main text style.
        let styles = TextStyles::of(ui);
        let style = crate::typography::TextStyle {
            font_size: styles.title4.font_size,
            ..styles.main
        }
        .medium();
        // Only standalone titles wrap. With actions the available width
        // is known only after the slots run, and the row has a fixed height.
        let standalone = self
            .title
            .filter(|_| self.start.is_none() && self.end.is_none())
            .map(|title| {
                let mut job = style.layout_job(ui, title, p.on_surface, ui.available_width());
                job.halign = Align::Center;
                crate::typography::layout_paragraph(ui, job)
            });
        let height = if let Some(text) = &standalone {
            text.size().y.round_to_pixels(ui.pixels_per_point())
        } else {
            let height = if glass {
                crate::GlassBottomSheetDefaults::BUTTON_SIZE
            } else {
                40.
            };
            if crate::typography::uses_platform_metrics(ui) {
                height.round_to_pixels(ui.pixels_per_point())
            } else {
                height
            }
        };
        Some(TitleRow {
            style,
            standalone,
            height,
        })
    }
}

struct TitleRow {
    style: crate::typography::TextStyle,
    standalone: Option<std::sync::Arc<egui::Galley>>,
    height: f32,
}

struct CustomSurface<'a> {
    paint: Box<dyn FnMut(BottomSheetSurfaceScope) -> Shape + 'a>,
    split_overscroll: bool,
}

fn restore_focus(ctx: &Context, layer: LayerId, target: Id) {
    if ctx.memory(|m| m.top_modal_layer()) != Some(layer) || Popup::is_any_open(ctx) {
        return;
    }
    if let Some(focused) = ctx.memory(|m| m.focused())
        && ctx
            .read_response(focused)
            .is_none_or(|w| w.layer_id != layer)
    {
        return;
    }
    if let Some(trigger) = ctx.read_response(target)
        && trigger.enabled()
        && trigger.sense.is_focusable()
        && trigger.layer_id != layer
    {
        trigger.request_focus();
        ctx.request_repaint();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Opening,
    Settling,
    Back,
    BackCancel,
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
    last: egui::Pos2,
    body: bool,
    pending: bool,
    can_pull: Option<bool>,
}

impl Drag {
    /// Return the sheet's part of a user delta. An upward pre-scroll restores
    /// the sheet before the list moves. On the first post-scroll, only an
    /// unconsumed downward pull may take the sheet along for the gesture.
    fn nested_delta(&mut self, delta: f32, y: f32, scroll_y: f32, density: f32) -> f32 {
        let pre = delta.min(0.).max(-y.max(0.));
        let remaining = delta - pre;
        let consumed = remaining.max(0.).min(scroll_y.max(0.));
        let available = remaining - consumed;
        let can_pull = self
            .can_pull
            .get_or_insert(available > 0. && consumed * density < 0.5);
        pre + if *can_pull { available.max(0.) } else { 0. }
    }
}

// BottomSheetContentLayout adds slideOffsetPx and dragOffsetY only at layout.
// Keep the unfinished slide on its own clock when input starts during entry.
#[derive(Clone, Copy)]
struct EntrySlide {
    y: f32,
    velocity: f32,
    start: Option<f64>,
    elapsed: f32,
    dim_start: f32,
}

#[derive(Clone, Copy)]
struct State {
    phase: Phase,
    entry: Option<EntrySlide>,
    previous_focus: Option<Id>,
    frame: u64,
    y: f32,
    velocity: f32,
    /// Last natural height, independent of IME and overscroll.
    natural_height: Option<f32>,
    measured: f32,
    content_height: f32,
    travel: f32,
    header: HeaderMotion,
    header_h: f32,
    header_extra: f32,
    back_from: f32,
    back_dim_from: f32,
    scroll_y: f32,
    body_offset: Option<f32>,
    scroll_area: Option<Id>,
    default_scroll: Option<Id>,
    drag: Option<Drag>,
    corner_press: bool,
    exit: Exit,
    dim_start: f32,
    dim: f32,
    elapsed: f32,
    animation_start: Option<f64>,
}

// IdTypeMap::remove_temp takes the retired value via mem::take.
// A live sheet always starts with the actual viewport height in show_with.
impl Default for State {
    fn default() -> Self {
        Self::new(1.)
    }
}

impl State {
    fn new(height: f32) -> Self {
        Self {
            phase: Phase::Opening,
            entry: None,
            previous_focus: None,
            frame: u64::MAX,
            y: height,
            velocity: 0.,
            natural_height: None,
            measured: height,
            content_height: height,
            travel: height,
            header: HeaderMotion::default(),
            header_h: 24.,
            header_extra: 0.,
            back_from: 0.,
            back_dim_from: 0.,
            scroll_y: 0.,
            body_offset: None,
            scroll_area: None,
            default_scroll: None,
            drag: None,
            corner_press: false,
            exit: Exit::default(),
            dim_start: 0.,
            dim: 0.,
            elapsed: 0.,
            animation_start: None,
        }
    }

    // A sheet opened over an existing keyboard has no unrestricted measurement yet.
    fn height(&self) -> f32 {
        self.natural_height.unwrap_or(self.measured)
    }

    fn drag_y(&self) -> f32 {
        if self.phase == Phase::Opening {
            0.
        } else {
            self.y
        }
    }

    fn placement_y(&self) -> f32 {
        // slideOffset reads the live parent or sheet size even though the
        // exit threshold is fixed. The frozen drag stays in screen points.
        if self.phase == Phase::Closing && self.exit.travel > 0. && self.travel != self.exit.travel
        {
            return self.exit.held + (self.y - self.exit.held) * (self.travel / self.exit.travel);
        }
        self.y + self.entry.map_or(0., |slide| slide.y)
    }

    fn overscrolling(&self) -> bool {
        self.y < 0. || self.entry.is_some_and(|slide| slide.y < 0.)
    }

    fn begin_interaction(&mut self, phase: Phase) {
        if self.phase == Phase::Opening && (self.y != 0. || self.velocity != 0. || self.dim < 1.) {
            self.entry = Some(EntrySlide {
                y: std::mem::take(&mut self.y),
                velocity: std::mem::take(&mut self.velocity),
                start: self.animation_start,
                elapsed: self.elapsed,
                dim_start: self.dim_start,
            });
        }
        self.begin(phase);
    }

    // SheetMotion.slideOffset uses normalized progress. A host change
    // rescales the slide and its velocity, never a user's drag. An exit
    // with a known crossing is projected only at placement until reversed.
    fn resize_entry(&mut self, travel: f32) {
        if self.travel != travel {
            let ratio = travel / self.travel;
            if self.phase == Phase::Opening {
                self.y *= ratio;
                self.velocity *= ratio;
            } else if self.phase == Phase::Closing && self.exit.travel == 0. {
                // The caller can reverse entry and rotate before the first
                // exit animation frame establishes its reference distance.
                self.y = self.exit.held + (self.y - self.exit.held) * ratio;
                self.velocity *= ratio;
            } else if let Some(entry) = &mut self.entry {
                entry.y *= ratio;
                entry.velocity *= ratio;
            }
        }
        self.travel = travel;
    }

    fn scroll_drag(&self) -> Option<Id> {
        self.scroll_area.map(|id| id.with("area"))
    }

    fn close(&mut self, dismissible: bool) {
        let drag_alpha = self.drag_alpha(dismissible);
        // Retain an interrupted slide's velocity, but stop a positive drag
        // rebound at its current offset before sliding the sheet down.
        let held = if self.phase == Phase::Opening {
            0.
        } else {
            self.velocity = if self.y > 0. {
                0.
            } else {
                self.velocity.max(0.)
            };
            self.y.max(0.)
        };
        if let Some(entry) = self.entry.take() {
            // Reverse the slide while retaining only the user's downward drag.
            self.y += entry.y;
            self.velocity = entry.velocity;
        }
        self.exit = Exit::new(held, drag_alpha, self.natural_height.is_none());
        self.begin(Phase::Closing);
    }

    fn exit_limit(&self, distance: f32) -> f32 {
        if self.phase != Phase::Closing {
            // A user fling owns the scrim until the entire panel has cleared.
            return self.height().min(distance);
        }
        if self.exit.travel > 0. {
            return self.exit.limit;
        }
        // Clamp only the remaining slide. With the IME up, a portrait
        // measurement can survive a change to landscape.
        let held = self.exit.held;
        if self.exit.wait_for_settle {
            return held + distance;
        }
        held + (self.height() - held - 1.).clamp(0., distance)
    }

    fn exit_complete(&self, distance: f32) -> bool {
        let limit = self.exit_limit(distance);
        if self.phase == Phase::Closing && self.exit.wait_for_settle {
            // Without an unrestricted measurement Compose waits for the
            // spring to settle, including its small overshoot.
            return (self.exit.travel == 0. && self.exit.held >= distance)
                || (self.y == limit && self.velocity == 0.);
        }
        self.y >= limit
    }

    fn begin(&mut self, phase: Phase) {
        if self.phase == Phase::Closing && phase == Phase::Opening {
            // Compose resets dragOffsetY and dimAlpha on re-entry. Preserve
            // only the slide and its velocity, and the independent dim tween.
            self.y -= self.exit.held;
            if self.exit.travel > 0. {
                // resize_entry converts both spring values to the new host.
                self.travel = self.exit.travel;
            }
        }
        self.dim_start = self.dim;
        self.elapsed = 0.;
        self.animation_start = None;
        self.phase = phase;
        self.drag = None;
    }

    fn frame_delta(&mut self, input: &egui::InputState, previous: Option<Phase>) -> f32 {
        // Compose samples whole play-time milliseconds. Quantize the
        // absolute clock, never each frame's delta (which would drift).
        let play_time = |start: f64| {
            let nanos = ((input.time - start) * 1e9).round() as u64;
            (nanos / 1_000_000) as f32 / 1000.
        };
        if let Some(entry) = &mut self.entry {
            let elapsed = play_time(*entry.start.get_or_insert(input.time));
            let dt = (elapsed - entry.elapsed).max(0.);
            (entry.y, entry.velocity) = Spring::slide().step(entry.y, entry.velocity, 0., dt);
            entry.elapsed = elapsed;
        }
        if !self.moving() {
            return input.stable_dt;
        }
        let start = match self.phase {
            Phase::BackCancel => *self.animation_start.get_or_insert(input.time),
            Phase::Settling | Phase::Fling if self.drag.is_none_or(|d| d.pending) => {
                // onDragStopped starts animateTo on UP. A held drag may
                // already have advanced the dim, but never the spring.
                if self.animation_start.is_none() {
                    self.dim_start = self.dim;
                    self.elapsed = 0.;
                }
                *self.animation_start.get_or_insert(input.time)
            }
            Phase::Opening | Phase::Closing => {
                // A new sheet schedules its slide after the triggering pass.
                // A modal dismissal was already scheduled after layout.
                let Some(previous) = previous else {
                    return 0.;
                };
                *self.animation_start.get_or_insert_with(|| {
                    if previous == self.phase {
                        input.time
                    } else {
                        // A caller toggled an existing sheet between frames.
                        input.time - f64::from(input.stable_dt)
                    }
                })
            }
            _ => return input.stable_dt,
        };
        (play_time(start) - self.elapsed).max(0.)
    }

    fn opacity(&self, dismissible: bool) -> f32 {
        self.dim * self.drag_alpha(dismissible)
    }

    fn drag_alpha(&self, dismissible: bool) -> f32 {
        if self.phase == Phase::Closing {
            return self.exit.drag_alpha;
        }
        if self.phase == Phase::BackCancel {
            // resetGesture starts the scrim tween only after dragOffsetY
            // returns to zero. A remeasurement must not change its start.
            let t = ((self.elapsed - 0.15) / 0.15).clamp(0., 1.);
            return 1. - self.back_dim_from * (1. - crate::fast_out_slow_in(t));
        }
        if dismissible && matches!(self.phase, Phase::Settling | Phase::Fling | Phase::Back) {
            (1. - self.y / self.height()).clamp(0., 1.)
        } else {
            1.
        }
    }

    fn moving(&self) -> bool {
        self.entry.is_some()
            || self.phase.closing()
            || self.phase == Phase::BackCancel
            || self.dim < 1.
            || (self.phase != Phase::Back
                && self.drag.is_none_or(|d| d.pending)
                && (self.y != 0. || self.velocity != 0.))
    }

    // A drag-only egui target can take the press before the modal backdrop.
    // Reject only a new grab outside the frame, never a drag leaving it.
    fn frame_input(
        &mut self,
        ctx: &Context,
        handle: Id,
        body: Id,
        clip: &crate::material::clip::PreparedClip,
        clipped_hit: bool,
    ) -> bool {
        if let Some(id) = ctx.drag_started_id()
            && (id == handle || id == body || Some(id) == self.scroll_drag())
            && ctx.dragged_id() == Some(id)
            && ctx.input(|i| i.pointer.press_origin().is_some_and(|p| !clip.contains(p)))
        {
            ctx.stop_dragging();
            self.drag = None;
            if Some(id) == self.scroll_drag() {
                // stop_dragging emits drag_stopped. Suppress its list fling.
                self.body_offset = Some(self.scroll_y);
            }
        }
        if !self.corner_press {
            return false;
        }
        let tapped = ctx.input(|i| {
            let p = &i.pointer;
            let valid = !crate::controls::pointer_cancelled(i) && i.multi_touch().is_none();
            self.corner_press = valid && p.primary_down() && p.has_pointer();
            valid
                && p.button_clicked(egui::PointerButton::Primary)
                && p.interact_pos().is_some_and(|p| !clip.contains(p))
        });
        tapped && (clipped_hit || ctx.interaction_snapshot(|s| s.clicked.is_none()))
    }

    fn gesture(&mut self, ctx: &Context, handle: Id, body: Id, allow: bool, nested: bool) -> bool {
        let (started, active, stopped) = ctx
            .interaction_snapshot(|input| (input.drag_started, input.dragged, input.drag_stopped));
        if self.drag.is_none() && started.is_none() {
            return false;
        }
        let (origin, position, down, released, now, pressed_at, cancelled) = ctx.input(|i| {
            // A second contact or focus loss can begin and end inside one
            // input batch. A normal touch UP is followed by PointerGone.
            let mut lifted = false;
            let interrupted = i.events.iter().any(|event| match event {
                egui::Event::WindowFocused(false)
                | egui::Event::Touch {
                    phase: egui::TouchPhase::Cancel,
                    ..
                } => true,
                egui::Event::PointerButton {
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    ..
                } => {
                    lifted = true;
                    false
                }
                egui::Event::PointerGone
                | egui::Event::Touch {
                    phase: egui::TouchPhase::Start,
                    ..
                } => self.drag.is_some() && !lifted,
                _ => false,
            });
            (
                i.pointer.press_origin(),
                i.pointer.interact_pos(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.time,
                i.pointer.press_start_time(),
                !i.focused
                    || i.multi_touch().is_some()
                    || (i.pointer.primary_down() && !i.pointer.has_pointer())
                    || interrupted,
            )
        });
        if let (Some(id), Some(start)) = (started, origin)
            && down
        {
            let from_body = id == body || Some(id) == self.scroll_drag();
            if id == handle || (from_body && nested && (allow || self.drag_y() > 0.)) {
                self.drag = Some(Drag {
                    last: start,
                    body: from_body,
                    // Sense::drag reports a press immediately. A stationary
                    // finger must not freeze or restart the running spring.
                    pending: true,
                    can_pull: None,
                });
            }
        }
        let Some(mut drag) = self.drag.take() else {
            return false;
        };
        // A pager or another drag target can take over while the pointer
        // is still down. On UP egui only reports the previous owner.
        let owner = active.or(stopped.filter(|_| released));
        let ours = owner.is_some_and(|id| {
            if drag.body {
                id == body || Some(id) == self.scroll_drag()
            } else {
                id == handle
            }
        });
        if cancelled || !ours || (drag.body && !nested) {
            if drag.body {
                // Do not hand the cancelled release velocity to ScrollArea.
                self.body_offset = Some(self.scroll_y);
            }
            if ours && active.is_some() {
                ctx.stop_dragging();
            }
            return false;
        }
        if drag.body && !allow {
            // A locked panel can still be returning from a damped handle
            // pull. Pre-scroll restores it, but post-scroll cannot pull it.
            drag.can_pull = Some(false);
        }
        let first = drag.pending;
        let moved = position.is_some_and(|pos| pos.y != drag.last.y);
        if let Some(pos) = position {
            if drag.body && drag.pending {
                let slop = ctx.options(|o| o.input_options.max_click_dist);
                // The first post-scroll locks the direction for the whole
                // gesture. A frame can contain several moves and even UP,
                // when egui no longer exposes the original press position.
                let movement = ctx.input(|i| {
                    let mut first = pos - drag.last;
                    for event in i.events.iter().rev() {
                        match event {
                            egui::Event::PointerButton {
                                button: egui::PointerButton::Primary,
                                pressed: true,
                                ..
                            } => break,
                            egui::Event::PointerMoved(p) => {
                                let delta = *p - drag.last;
                                if delta.abs().max_elem() > slop {
                                    first = delta;
                                }
                            }
                            _ => {}
                        }
                    }
                    first
                });
                if movement.abs().max_elem() <= slop {
                    // A drag-only ScrollArea can take the press immediately.
                    // Wait for the axis before handing any delta to the sheet.
                    self.body_offset = Some(self.scroll_y);
                    if down {
                        self.drag = Some(drag);
                    }
                    return false;
                }
                if movement.x.abs() > movement.y.abs() {
                    // The pager handles this swipe after the sheet has laid
                    // out the body. Do not apply the first vertical wobble.
                    self.body_offset = Some(self.scroll_y);
                    return false;
                }
                if movement.y < 0. {
                    // A downward reversal within this frame cannot turn an
                    // upward list scroll into a pull on the sheet.
                    drag.can_pull = Some(false);
                }
            }
            let mut delta = pos.y - drag.last.y;
            drag.last = pos;
            // onPreScroll cancels a running settle before the list consumes
            // its delta. Keep tracking the gesture for reversal and pre-fling
            // even when this first move goes entirely to the scrolled body.
            let catch_settle = drag.body
                && drag.pending
                && delta != 0.
                && self.y > 0.
                && matches!(self.phase, Phase::Settling | Phase::Fling);
            if drag.body && delta != 0. {
                let sheet =
                    drag.nested_delta(delta, self.drag_y(), self.scroll_y, ctx.pixels_per_point());
                if sheet != 0. || catch_settle {
                    self.body_offset = Some((self.scroll_y - (delta - sheet)).max(0.));
                } else if drag.pending {
                    // While the panel is moving the pointer can land between
                    // the previous viewport and the body's current hit area.
                    // If our nested target won the press, transfer capture to
                    // the list before it processes this frame's movement.
                    if down
                        && active == Some(body)
                        && let Some(list) = self.scroll_drag()
                    {
                        ctx.set_dragged_id(list);
                    }
                    // The list keeps this drag even on a later reversal.
                    return false;
                }
                delta = sheet;
            }
            if delta != 0. || catch_settle {
                // Catching a rebound restarts its clock even though the
                // phase stays Settling. A stationary press keeps it running.
                if drag.pending {
                    self.begin_interaction(Phase::Settling);
                    if !drag.body {
                        self.header.start_handle_drag();
                    }
                }
                drag.pending = false;
                self.velocity = 0.;
                self.y = drag_offset(self.y, delta, allow);
                if drag.body {
                    self.y = self.y.max(0.);
                    if allow && self.y > ctx.screen_rect().height() {
                        // Post-scroll beyond the window completes dismissal
                        // even if the finger hasn't been released yet.
                        return true;
                    }
                }
            }
        }
        // Use the final direction of the user's movement for both the
        // dismissal decision and the spring. The pointer's 100 ms average
        // can still point down after the user has reversed to keep the sheet.
        // Store the history separately so copying State never clones samples.
        let mut velocity = 0.;
        if !drag.pending && (moved || released) {
            ctx.data_mut(|d| {
                let history = d.get_temp_mut_or_default::<GestureVelocity>(handle);
                // PointerInputChange timestamps use whole milliseconds.
                // Round the absolute clock to nanoseconds first so a frame
                // on an exact millisecond cannot fall into the previous one.
                let stamp = |time: f64| ((time * 1e9).round() / 1e6).floor() / 1000.;
                if first {
                    *history = GestureVelocity::default();
                    if let Some((time, start)) = pressed_at.zip(origin) {
                        history.add(stamp(time), start.y);
                    }
                }
                history.add(stamp(now), drag.last.y);
                if released {
                    velocity = history.draggable_velocity().unwrap_or_default();
                }
            });
        }
        if down {
            self.drag = Some(drag);
        } else if !drag.pending && released && (!drag.body || self.y > 0.) {
            if drag.body {
                self.body_offset.get_or_insert(self.scroll_y);
            }
            self.velocity = if allow { velocity } else { velocity.min(0.) };
            return should_dismiss(self.y, velocity, allow);
        }
        false
    }

    fn advance(&mut self, dt: f32, viewport: f32, motion: SheetMotion, animate: bool) {
        // A held drag or predictive back is driven by input, not the timer.
        if !self.moving() {
            return;
        }
        let glass = motion == SheetMotion::Glass;
        let target = match self.phase {
            Phase::Closing => {
                let travel = if glass { self.travel } else { viewport };
                if !animate || self.exit_complete(travel) {
                    self.dim = 0.;
                    self.y = self.y.max(travel);
                    self.velocity = 0.;
                    return;
                }
                let limit = self.exit_limit(travel);
                self.exit
                    .target(travel, limit, glass, (self.y, self.velocity))
            }
            Phase::Fling => viewport,
            _ => 0.,
        };
        self.elapsed += dt;
        let fade_in = |from: f32, elapsed: f32| {
            let t = if animate {
                (elapsed / 0.30).min(1.)
            } else {
                1.
            };
            from + (1. - from) * (1. - (1. - t).powi(3))
        };
        self.dim = if let Some(entry) = self.entry {
            let dim = fade_in(entry.dim_start, entry.elapsed);
            if !animate || (entry.y == 0. && entry.velocity == 0. && dim == 1.) {
                self.entry = None;
                self.dim_start = 1.;
            }
            dim
        } else {
            match self.phase {
                Phase::Fling => self.dim_start,
                Phase::Closing => self.dim_start * self.exit.alpha(self.elapsed),
                _ => fade_in(self.dim_start, self.elapsed),
            }
        };
        if self.phase == Phase::Back || self.drag.is_some_and(|d| !d.pending) {
            return;
        }
        if self.phase == Phase::BackCancel {
            let t = (self.elapsed / 0.15).min(1.);
            self.y = self.back_from * (1. - crate::fast_out_slow_in(t));
            let duration = if self.back_dim_from > 0. { 0.30 } else { 0.15 };
            if !animate || self.elapsed >= duration {
                self.y = 0.;
                self.phase = Phase::Settling;
                self.animation_start = None;
            }
            return;
        }
        if !animate {
            self.y = target;
            self.velocity = 0.;
            return;
        }
        if dt == 0. || (self.y == target && self.velocity == 0.) {
            return;
        }
        let spring = match self.phase {
            Phase::Settling if glass => Spring::new(0.85, 0.35),
            Phase::Settling => Spring::new(0.85, 0.4),
            Phase::Fling if !glass => Spring::new(0.85, 0.4),
            _ => Spring::slide(),
        };
        (self.y, self.velocity) = spring.step(self.y, self.velocity, target, dt);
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
mod interaction_tests;

#[cfg(test)]
mod velocity_tests;

#[cfg(test)]
mod exit_tests;

#[cfg(test)]
mod host_tests;

#[cfg(test)]
mod pane_tests;

#[cfg(test)]
mod measurement_tests;

#[cfg(test)]
mod overlay_tests;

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
    fn reopening_drops_the_frozen_rebound_but_preserves_the_exit_slide() {
        let mut s = State::new(240.);
        s.advance(1., 600., SheetMotion::Default, false);
        s.begin(Phase::Settling);
        s.y = 90.;
        s.advance(0.02, 600., SheetMotion::Default, true);
        assert!(s.velocity < 0.);
        let (y, dim) = (s.y, s.opacity(true));
        s.close(true);
        assert_eq!(s.opacity(true), dim);
        s.advance(0.016, 600., SheetMotion::Default, true);
        assert!(s.y > y);
        let slide = s.y - y;
        let velocity = s.velocity;
        let fade = s.opacity(true) / dim;
        s.begin(Phase::Opening);
        assert_eq!(s.y, slide);
        assert_eq!(s.velocity, velocity);
        assert!((s.opacity(true) - fade).abs() < 0.0001);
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
