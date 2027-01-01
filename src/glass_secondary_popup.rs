// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Apache-2.0 GlassSecondaryPopup.kt and GlassPopupSurface.kt.

//! A secondary glass panel that grows from a row in a primary menu.
//!
//! Pass the row's resting screen-space bounds while open. Keep the primary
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
    GlassSurface, Palette,
    glass_popup::{
        GlassPopupSizing, OutsidePress, clear_transform, dismiss_layer, outside_release,
        popup_rows, release_targets, replay_layer, spring,
    },
    list_popup::{RecordedRows, fit_recording, replay_rows, store_popup_with_input, viewport_key},
    typography::TextStyles,
};
use egui::{
    Area, Context, Event, Id, InnerResponse, LayerId, Margin, Order, Rect, Sense, Ui, Vec2,
    emath::TSTransform, pos2, vec2,
};
use std::hash::Hash;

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
            if open {
                // A committed Back fraction belongs only to the old exit.
                // On reversal the independent bounds spring keeps its velocity.
                self.back = 0.;
                self.back_velocity = 0.;
            }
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
        if open && back > 0. {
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
    rows: RecordedRows,
    palette: Palette,
    scroll: Id,
}

#[derive(Default, Clone)]
struct State {
    motion: Motion,
    picture: Option<Picture>,
    custom_probe: Vec2,
    anchor: Option<Rect>,
    frame: Option<Rect>,
    previous_focus: Option<Id>,
    outside: OutsidePress,
}

impl State {
    fn outside_release(&mut self, events: &[Event], host: Rect) -> bool {
        outside_release(&mut self.outside, events, host, self.frame)
    }
}

struct Rows<M, C> {
    styles: Option<TextStyles>,
    measure: Option<M>,
    content: C,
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
    sizing: GlassPopupSizing,
    bounds: Option<Rect>,
    rtl: bool,
    radius: f32,
    padding: Margin,
    back: f32,
    primary: Option<(Id, Rect, f32)>,
    dismiss: Option<Box<dyn FnOnce() + 'a>>,
    finished: Option<Box<dyn FnOnce() + 'a>>,
}

impl<'a> GlassSecondaryPopup<'a> {
    /// The anchor is the clicked primary row in global, logical coordinates.
    pub fn new(id_salt: impl Hash, anchor_bounds: Rect) -> Self {
        let mut sizing = GlassPopupSizing::default();
        sizing.min_width = anchor_bounds
            .width()
            .clamp(sizing.min_width, sizing.max_width);
        Self {
            id: Id::new(("miuix.glass.secondary", id_salt)),
            anchor: anchor_bounds,
            surface: GlassSurface::new(),
            sizing,
            bounds: None,
            rtl: false,
            radius: 24.,
            padding: Margin::symmetric(0, 8),
            back: 0.,
            primary: None,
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

    /// Set the secondary panel's limits. A subsequent width override matches
    /// the measured primary panel, as in the cascading glass menu.
    pub fn sizing(mut self, sizing: GlassPopupSizing) -> Self {
        self.sizing = sizing.sanitized();
        self
    }

    /// Use the primary panel's measured width, subject to the host bounds.
    pub fn width(mut self, width: f32) -> Self {
        if width.is_finite() {
            self.sizing.min_width = width.max(1.);
            self.sizing.max_width = self.sizing.max_width.max(self.sizing.min_width);
        }
        self
    }

    pub fn max_height(mut self, height: f32) -> Self {
        if height.is_finite() {
            self.sizing.max_height = height.max(1.);
        }
        self
    }

    pub fn safe_margin(mut self, margin: f32) -> Self {
        if margin.is_finite() {
            self.sizing.safe_margin = margin.max(0.);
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

    pub(crate) fn primary(mut self, id: Id, trigger: Rect, visibility: f32) -> Self {
        self.primary = Some((id, trigger, visibility));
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

    // Both the overlay and the panel are children of the menu-visibility
    // layer. Its origin is the toolbar button in window coordinates.
    fn parent_transform(&self, anchor: Rect) -> TSTransform {
        let Some((_, trigger, progress)) = self.primary else {
            return TSTransform::IDENTITY;
        };
        if !trigger.is_positive() || !trigger.is_finite() {
            return TSTransform::IDENTITY;
        }
        let closed_scale = (trigger.width() / anchor.width()).clamp(0., 1.);
        let scale = egui::lerp(closed_scale..=1., progress);
        TSTransform::new(trigger.center().to_vec2() * (1. - scale), scale)
    }

    /// Return live content while open. During dismissal only a retained display
    /// list is replayed, so the parent can immediately accept the next press.
    pub fn show<R>(
        self,
        ctx: &Context,
        open: &mut bool,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> Option<InnerResponse<R>> {
        self.show_with(ctx, open, None, None::<fn(&Ui, bool) -> Vec2>, content)
            .0
    }

    // A closing panel still owns the child layer, anchor and scroll offset
    // until its exit completes. Report this separately from live row output.
    pub(crate) fn show_with<R>(
        mut self,
        ctx: &Context,
        open: &mut bool,
        styles: Option<TextStyles>,
        measure: Option<impl FnOnce(&Ui, bool) -> Vec2>,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> (Option<InnerResponse<R>>, bool) {
        let key = viewport_key(ctx, self.id.with("state"));
        let mut state = ctx
            .data_mut(|d| d.remove_temp::<State>(key))
            .unwrap_or_default();
        if !*open && state.anchor.is_none() {
            return (None, false);
        }
        let screen = ctx.screen_rect();
        let host = self
            .bounds
            .map_or(screen, |bounds| screen.intersect(bounds));
        self.sizing = self.sizing.constrained(host, ctx.pixels_per_point());
        let allowed = host.is_positive() && self.sizing.maximum().min_elem() > 0.;
        let opening = *open && !state.motion.open;
        let valid_anchor = self.anchor.is_finite() && self.anchor.is_positive();
        if opening && (!allowed || !valid_anchor) {
            *open = false;
        } else if *open && valid_anchor {
            // Reflow can move the primary row while this submenu is open.
            // Keep its last valid resting bounds for the frozen exit.
            state.anchor = Some(self.anchor);
            if opening {
                state.outside = OutsidePress::default();
                state.previous_focus = ctx.memory(|m| m.focused());
            }
        }
        let input_host = crate::menus::host::Host::new(ctx, self.id, host, self.bounds.is_none());
        let layer = input_host.layer;
        if !*open {
            clear_transform(ctx, layer);
        }
        let Some(anchor) = state.anchor else {
            return (None, false);
        };
        let was_open = state.motion.open;
        // A single-pass host can deliver Back before the first child layout.
        // Only backdrop gestures need a previous frame's visible bounds.
        let mut requested = *open
            && ctx.input_mut(|i| {
                let back = crate::nav::take_discrete_back(i);
                let reverse = if self.rtl {
                    egui::Key::ArrowRight
                } else {
                    egui::Key::ArrowLeft
                };
                let parent =
                    self.primary.is_some() && i.consume_key(egui::Modifiers::NONE, reverse);
                back || parent || (was_open && state.outside_release(&i.events, host))
            });
        if requested || !allowed {
            *open = false;
            clear_transform(ctx, layer);
        }
        let now = ctx.input(|i| i.time);
        let animate = ctx.style().animation_time > 0.;
        state.motion.update(now, *open, self.back, animate);
        let mut output = None;
        if *open {
            let result = self.layout(
                ctx,
                layer,
                host,
                anchor,
                &mut state,
                Rows {
                    styles,
                    measure,
                    content,
                },
            );
            input_host.consume_scroll(ctx);
            if result.response.should_close() {
                *open = false;
                requested = true;
                state.motion.update(now, false, self.back, animate);
                release_targets(ctx, layer);
            }
            output = Some(result);
        }
        // We took the old state before layout. Only a nested show with the
        // same viewport and salt could have installed a new owner since.
        let replaced = || ctx.data(|d| d.get_temp::<State>(key).is_some());
        if !*open && (was_open || requested) {
            state.outside = OutsidePress::default();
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
                    // Never finish or replay an old exit over its replacement.
                    if replaced() {
                        return (output, true);
                    }
                }
            }
        }
        if !*open && state.motion.progress == 0. && state.motion.velocity == 0. {
            if let Some(picture) = state.picture {
                ctx.data_mut(|d| d.remove::<egui::scroll_area::State>(picture.scroll));
            }
            if output.is_some() {
                store_popup_with_input(ctx, key, None::<State>, [None; 2], Some(layer));
            }
            if let Some(callback) = self.finished {
                callback();
                if replaced() {
                    return (output, true);
                }
                // The owner may have reopened after we sampled its flag.
                // A settled spring no longer schedules a frame of its own.
                ctx.request_discard("Read the updated glass submenu visibility");
                if !ctx.will_discard() {
                    ctx.request_repaint();
                }
            }
            return (output, false);
        }
        if let Some(picture) = &mut state.picture {
            if output.is_none() {
                picture.rows.refresh(ctx);
            }
            let clip = self.clip(anchor, picture.settled, state.motion.fraction());
            let place = if host == picture.rows.host || !allowed {
                TSTransform::IDENTITY
            } else {
                // The row anchor and the collapsing panel must move together.
                let size = picture.settled.size();
                let fit = fit_recording(size, self.sizing.maximum());
                let end = place_glass_secondary_popup(
                    anchor,
                    size * fit,
                    self.sizing.safe_margin,
                    host,
                    self.rtl,
                );
                TSTransform::new(end.min.to_vec2() - picture.settled.min.to_vec2() * fit, fit)
            };
            let transform = self.parent_transform(place * anchor) * place;
            state.frame = Some(transform * clip);
            // The independent clip returns to the row. Closing both levels
            // also scales and fades it around the original toolbar icon.
            let (parent, alpha) = if let Some((id, _, progress)) = self.primary {
                let parent = LayerId::new(Order::Foreground, viewport_key(ctx, id));
                ctx.set_sublayer(parent, layer);
                (parent, progress)
            } else {
                (layer, 1.)
            };
            if alpha > 0. && allowed && !ctx.will_discard() {
                let mut painter = ctx
                    .layer_painter(replay_layer(ctx, parent))
                    .with_clip_rect(host);
                painter.set_opacity(alpha);
                picture.paint(
                    &painter,
                    transform,
                    clip,
                    self.surface.corner_radius(self.radius * transform.scaling),
                );
            }
        }
        if state.motion.progress != f32::from(*open)
            || state.motion.velocity != 0.
            || (*open && (state.motion.back != self.back || state.motion.back_velocity != 0.))
        {
            ctx.request_repaint();
        }
        let scroll = state.picture.as_ref().map(|picture| picture.scroll);
        let input = ctx.layer_transform_to_global(layer).map(|_| layer);
        store_popup_with_input(ctx, key, Some(state), [scroll, None], input);
        (output, true)
    }

    fn layout<R>(
        &self,
        ctx: &Context,
        layer: LayerId,
        host: Rect,
        anchor: Rect,
        state: &mut State,
        rows: Rows<impl FnOnce(&Ui, bool) -> Vec2, impl FnOnce(&mut Ui) -> R>,
    ) -> InnerResponse<R> {
        let minimum = self.sizing.min_width;
        let maximum = self.sizing.max_width;
        let width = state
            .picture
            .as_ref()
            .map_or(minimum, |p| p.settled.width().clamp(minimum, maximum));
        let size = vec2(width, self.sizing.max_height);
        let height = state
            .picture
            .as_ref()
            .map_or(size.y, |p| p.settled.height().min(size.y));
        let place = |width, height| {
            place_glass_secondary_popup(
                anchor,
                vec2(width, height),
                self.sizing.safe_margin,
                host,
                self.rtl,
            )
        };
        let frame = self.clip(anchor, place(width, height), state.motion.fraction());
        let transform = self.parent_transform(anchor);
        ctx.set_transform_layer(layer, transform);
        let local_host = transform.inverse() * host;
        let start = ctx.graphics_mut(|g| g.entry(layer).next_idx().0);
        let mut area = Area::new(layer.id)
            .order(Order::Foreground)
            .movable(false)
            .sense(Sense::hover())
            .constrain(false)
            .fade_in(false)
            .default_size(size)
            .fixed_pos(frame.min)
            .show(ctx, |ui| {
                ui.set_clip_rect(local_host);
                dismiss_layer(ui, self.id, local_host);
                ui.set_clip_rect(frame.intersect(local_host));
                ui.set_opacity(1.);
                let palette = Palette::of(ui);
                let layout = |ui: &mut Ui| {
                    let custom = rows.measure.is_none().then_some(maximum > minimum);
                    let probe = rows
                        .measure
                        .map_or(state.custom_probe, |measure| measure(ui, maximum > minimum));
                    let intrinsic = probe + self.padding.sum();
                    let measured = intrinsic.x.clamp(minimum, maximum);
                    ui.set_width(measured);
                    let height = if probe.y > 0. {
                        intrinsic.y.min(size.y)
                    } else {
                        size.y
                    };
                    let (inner, scroll, next) =
                        popup_rows(ui, height, self.padding, self.rtl, custom, rows.content);
                    let target = if custom.is_some() {
                        (next.x + self.padding.sum().x).clamp(minimum, maximum)
                    } else {
                        measured
                    };
                    (inner, scroll, palette, target, next)
                };
                if let Some(styles) = rows.styles {
                    styles.scope(ui, layout).inner
                } else {
                    layout(ui)
                }
            });
        let (inner, scroll, palette, measured, probe) = area.inner;
        let measured_height = if probe.y > 0. {
            (probe.y + self.padding.sum().y).min(size.y)
        } else {
            area.response.rect.height().min(size.y)
        };
        let settled = place(measured, measured_height);
        let actual = self.clip(anchor, settled, state.motion.fraction());
        let tolerance = 0.5 / ctx.pixels_per_point();
        if actual.min.distance(frame.min) > tolerance
            || (measured - width).abs() > tolerance
            || (actual.height() - frame.height()).abs() > tolerance
            || (state.custom_probe - probe).abs().max_elem() > tolerance
        {
            ctx.request_discard("Align secondary menu to its measured rows");
            if !ctx.will_discard() {
                ctx.request_repaint();
            }
        }
        state.custom_probe = probe;
        let delta = actual.min - area.response.rect.min;
        if delta != Vec2::ZERO && !ctx.will_discard() {
            let painted = transform * TSTransform::from_translation(delta);
            crate::input::transform::replay_ime(ctx, layer, transform, painted);
        }
        let previous = state.picture.take().map(|p| p.rows);
        state.picture = Some(Picture {
            origin: area.response.rect.min,
            settled,
            rows: RecordedRows::capture(ctx, layer, start, host, previous),
            palette,
            scroll,
        });
        area.response.rect = actual;
        area.response.interact_rect = actual.intersect(local_host);
        InnerResponse {
            inner,
            response: area.response,
        }
    }
}

impl Picture {
    fn paint(
        &self,
        painter: &egui::Painter,
        transform: TSTransform,
        frame: Rect,
        surface: GlassSurface,
    ) {
        let panel = transform * frame;
        painter.add(surface.popup_face(painter, self.palette, panel));
        let delta = frame.min - self.origin;
        replay_rows(
            painter,
            &self.rows.shapes,
            panel,
            transform * TSTransform::from_translation(delta),
        );
    }
}
