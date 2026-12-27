// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//
// Rust adaptation of the Apache-2.0 Surface.kt, FloatingToolbar.kt and Tooltip.kt.

//! Content surfaces, floating groups of actions and anchored tooltips.
//!
//! ```
//! use miuix::toolbar::{FloatingToolbar, TooltipBox};
//! fn actions(ui: &mut egui::Ui) {
//!     FloatingToolbar::new().show(ui, |ui| {
//!         TooltipBox::new("Edit selection").show(ui, |ui| ui.button("Edit"));
//!         TooltipBox::new("Remove selection").show(ui, |ui| ui.button("Delete"));
//!     });
//! }
//! ```

use crate::{
    Palette,
    geometry::{squircle_points, squircle_shape},
    motion,
    press_feedback::PressFeedbackType,
};
use egui::{
    Align2, Area, Color32, Context, CursorIcon, FontId, Frame, Id, InnerResponse, Key, LayerId,
    Margin, Modifiers, Order, Rect, Response, Sense, Shape, Stroke, Ui, UiBuilder, Vec2, pos2,
    vec2,
};
use std::hash::Hash;

fn margin(v: Vec2) -> Margin {
    Margin::symmetric(v.x.round().max(0.) as i8, v.y.round().max(0.) as i8)
}

pub(crate) fn shadow(rect: Rect, radius: f32, blur: f32, alpha: u8) -> Shape {
    egui::epaint::Shadow {
        blur: blur.round() as u8,
        color: Color32::from_black_alpha(alpha),
        ..Default::default()
    }
    .as_shape(
        rect,
        radius.min(rect.width().min(rect.height()) * 0.5).round() as u8,
    )
    .into()
}

/// A content-sized surface. The default is rectangular, with no border or shadow.
/// A clickable surface reports activation in the returned `response`.
#[derive(Clone, Copy, Debug)]
#[must_use = "Call show to lay out the surface"]
pub struct Surface {
    color: Option<Color32>,
    content_color: Option<Color32>,
    radius: f32,
    border: Option<Stroke>,
    blur: f32,
    padding: Vec2,
    clickable: bool,
    feedback: PressFeedbackType,
    held: bool,
    enabled: bool,
}

impl Default for Surface {
    fn default() -> Self {
        Self::new()
    }
}

impl Surface {
    pub const fn new() -> Self {
        Self {
            color: None,
            content_color: None,
            radius: 0.,
            border: None,
            blur: 0.,
            padding: Vec2::ZERO,
            clickable: false,
            feedback: PressFeedbackType::None,
            held: false,
            enabled: true,
        }
    }

    pub fn color(mut self, color: Color32) -> Self {
        self.color = Some(color);
        self
    }

    pub fn content_color(mut self, color: Color32) -> Self {
        self.content_color = Some(color);
        self
    }

    pub fn corner_radius(mut self, radius: f32) -> Self {
        self.radius = radius.max(0.);
        self
    }

    /// A width of zero requests one physical pixel.
    pub fn border(mut self, border: impl Into<Stroke>) -> Self {
        self.border = Some(border.into());
        self
    }

    pub fn shadow_elevation(mut self, elevation: f32) -> Self {
        self.blur = elevation.max(0.) * 2.5;
        self
    }

    pub fn padding(mut self, padding: Vec2) -> Self {
        self.padding = padding;
        self
    }

    pub fn clickable(mut self, clickable: bool) -> Self {
        self.clickable = clickable;
        self
    }

    /// Enable press tracking and transform the entire surface, including its
    /// shadow, border and child widgets. Use `clickable(true)` to also show tint.
    pub fn press_feedback(mut self, feedback: PressFeedbackType) -> Self {
        self.feedback = feedback;
        self
    }

    /// Retain the pressed appearance after release, e.g. while a menu is open.
    pub fn hold_down(mut self, held: bool) -> Self {
        self.held = held;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn show<R>(self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        self.paint(ui, false, content)
    }

    fn paint<R>(
        self,
        ui: &mut Ui,
        toolbar: bool,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        let p = Palette::of(ui);
        let interactive = self.clickable || self.feedback != PressFeedbackType::None;
        let sense = if interactive {
            Sense::click()
        } else if toolbar {
            // Consume taps on the background without adding an empty tab stop.
            Sense::click() - Sense::focusable_noninteractive()
        } else {
            Sense::hover()
        };
        // Register before the child controls, so their own clicks take precedence.
        let mut builder = UiBuilder::new().sense(sense);
        if !self.enabled {
            builder = builder.disabled();
        }
        let base = ui.painter().add(Shape::Noop);
        let mut out = ui.scope_builder(builder, |ui| {
            ui.visuals_mut().override_text_color = Some(self.content_color.unwrap_or(p.on_surface));
            if self.feedback != PressFeedbackType::None {
                // Plain captions belong to the press target. Explicitly
                // selectable labels and other child controls still win clicks.
                ui.style_mut().interaction.selectable_labels = false;
            }
            Frame::NONE
                .inner_margin(margin(self.padding))
                .show(ui, content)
                .inner
        });
        let rect = out.response.rect;
        if !rect.is_positive() || !ui.is_rect_visible(rect) {
            return out;
        }
        let mut layers = Vec::with_capacity(3);
        if self.blur > 0. {
            layers.push(shadow(rect, self.radius, self.blur, 26));
        }
        layers.push(squircle_shape(
            rect,
            self.radius,
            self.color.unwrap_or(p.surface),
        ));
        if self.clickable && out.response.enabled() {
            let hover = out.response.hovered() || out.response.has_focus();
            let active = self.held || out.response.is_pointer_button_down_on();
            let alpha = motion::spring(
                ui,
                out.response.id.with("surface"),
                if active {
                    0.14
                } else if hover {
                    0.08
                } else {
                    0.
                },
            );
            if alpha > 0. {
                let tint = if p.dark {
                    Color32::WHITE
                } else {
                    Color32::BLACK
                };
                layers.push(squircle_shape(
                    rect,
                    self.radius,
                    tint.gamma_multiply(alpha),
                ));
            }
        }
        if interactive && out.response.enabled() {
            out.response = out.response.on_hover_cursor(CursorIcon::PointingHand);
        }
        ui.painter().set(base, Shape::Vec(layers));
        if let Some(mut stroke) = self.border {
            let density = ui.pixels_per_point();
            stroke.width = (stroke.width * density).ceil().max(1.) / density;
            if stroke.width * 2. >= rect.width().min(rect.height()) {
                ui.painter()
                    .add(squircle_shape(rect, self.radius, stroke.color));
            } else {
                let half = stroke.width * 0.5;
                let path = squircle_points(rect.shrink(half), (self.radius - half).max(0.));
                if path.len() >= 3 {
                    ui.painter().add(Shape::closed_line(path, stroke));
                }
            }
        }
        self.feedback.apply(ui, &out.response, base, self.held);
        out
    }
}

/// A compact toolbar with an optional perimeter divider. `show` participates
/// in the parent layout. `show_at` floats against a viewport anchor.
#[derive(Clone, Copy, Debug)]
#[must_use = "Call show or show_at to place the toolbar"]
pub struct FloatingToolbar {
    surface: Surface,
    outside: Vec2,
    divider: bool,
    vertical: bool,
    spacing: f32,
}

impl Default for FloatingToolbar {
    fn default() -> Self {
        Self::new()
    }
}

impl FloatingToolbar {
    /// Apply the default 12 × 8 outer padding. Inner padding and spacing are
    /// owned by the caller, as in the original toolbar's content slot.
    pub fn new() -> Self {
        Self {
            surface: Surface::new().corner_radius(50.).shadow_elevation(4.),
            outside: vec2(12., 8.),
            divider: false,
            vertical: false,
            spacing: 0.,
        }
    }

    pub fn vertical(mut self, vertical: bool) -> Self {
        self.vertical = vertical;
        self
    }

    pub fn color(mut self, color: Color32) -> Self {
        self.surface = self.surface.color(color);
        self
    }

    pub fn corner_radius(mut self, points: f32) -> Self {
        self.surface = self.surface.corner_radius(points);
        self
    }

    pub fn outside_padding(mut self, padding: Vec2) -> Self {
        self.outside = padding;
        self
    }

    pub fn inside_padding(mut self, padding: Vec2) -> Self {
        self.surface = self.surface.padding(padding);
        self
    }

    pub fn spacing(mut self, points: f32) -> Self {
        self.spacing = points.max(0.);
        self
    }

    pub fn shadow_elevation(mut self, elevation: f32) -> Self {
        // The upstream toolbar uses its fixed 10dp shadow for positive elevations.
        self.surface.blur = if elevation > 0. { 10. } else { 0. };
        self
    }

    /// Reserve a 0.75-point divider around the toolbar, rounded per side
    /// to physical pixels like Compose layout padding.
    pub fn show_divider(mut self, show: bool) -> Self {
        self.divider = show;
        self
    }

    pub fn show<R>(mut self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let p = Palette::of(ui);
        self.surface.color.get_or_insert(p.surface_container);
        self.surface.content_color = Some(p.on_surface_container);
        Frame::NONE
            .inner_margin(margin(self.outside))
            .show(ui, |ui| {
                let body = |ui: &mut Ui| {
                    self.surface.paint(ui, true, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::splat(self.spacing);
                        if self.vertical {
                            ui.vertical(content).inner
                        } else {
                            ui.horizontal(content).inner
                        }
                    })
                };
                if !self.divider {
                    return body(ui).inner;
                }
                // The divider is the outer background. The shadow belongs
                // to the smaller surface inside it and must follow it in paint order.
                let ppp = ui.pixels_per_point();
                let inset = (0.75 * ppp).round() / ppp;
                let base = ui.painter().add(Shape::Noop);
                let bounds = ui.available_rect_before_wrap().shrink(inset);
                let mut inner = ui.new_child(UiBuilder::new().max_rect(bounds));
                let result = body(&mut inner);
                let outer = result.response.rect.expand(inset);
                ui.advance_cursor_after_rect(outer);
                ui.painter()
                    .set(base, squircle_shape(outer, self.surface.radius, p.divider));
                result.inner
            })
    }

    pub fn show_at<R>(
        self,
        ctx: &Context,
        id: impl Hash,
        anchor: Align2,
        offset: Vec2,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        Area::new(Id::new(("miuix_toolbar", id)))
            .order(Order::Foreground)
            .anchor(anchor, offset)
            .show(ctx, |ui| self.show(ui, content).inner)
    }
}

/// Preferred side. Start and end respect the anchor UI's layout direction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TooltipAnchorPosition {
    Above,
    #[default]
    Below,
    Left,
    Right,
    Start,
    End,
}

impl TooltipAnchorPosition {
    fn place(self, anchor: Rect, screen: Rect, size: Vec2, gap: f32, rtl: bool) -> (Rect, Self) {
        use TooltipAnchorPosition::*;
        let preferred = match self {
            Start if rtl => Right,
            End if rtl => Left,
            Start => Left,
            End => Right,
            side => side,
        };
        let left = anchor.left() - size.x - gap;
        let right = anchor.right() + gap;
        let top = anchor.top() - size.y - gap;
        let bottom = anchor.bottom() + gap;
        let fits_left = left >= screen.left();
        let fits_right = right + size.x <= screen.right();
        let fits_top = top >= screen.top();
        let fits_bottom = bottom + size.y <= screen.bottom();
        let side = match preferred {
            Above if !fits_top && fits_bottom => Below,
            Below if !fits_bottom && fits_top => Above,
            Left if !fits_left && fits_right => Right,
            Right if !fits_right && fits_left => Left,
            side => side,
        };
        let mut min = anchor.center() - size * 0.5;
        match side {
            Above => min.y = top,
            Below => min.y = bottom,
            Left => min.x = left,
            Right => min.x = right,
            _ => unreachable!(),
        }
        let min = min.min(screen.max - size).max(screen.min);
        (Rect::from_min_size(min, size), side)
    }
}

/// Miuix plain tooltip. The original anchor response remains usable for clicks.
#[derive(Clone, Copy, Debug)]
#[must_use = "Call show or attach to anchor the tooltip"]
pub struct TooltipBox<'a> {
    text: &'a str,
    position: TooltipAnchorPosition,
    enabled: bool,
    persistent: bool,
    caret: bool,
    gap: f32,
    max_width: f32,
    container: Option<Color32>,
    content: Option<Color32>,
    visible: Option<bool>,
}

#[derive(Clone, Copy, Default)]
struct Trigger {
    over: bool,
    visible: bool,
    touch: bool,
}

impl<'a> TooltipBox<'a> {
    pub fn new(text: &'a str) -> Self {
        Self {
            text,
            position: TooltipAnchorPosition::Below,
            enabled: true,
            persistent: false,
            caret: false,
            gap: 8.,
            max_width: 200.,
            container: None,
            content: None,
            visible: None,
        }
    }

    pub fn positioning(mut self, position: TooltipAnchorPosition) -> Self {
        self.position = position;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn persistent(mut self, persistent: bool) -> Self {
        self.persistent = persistent;
        self
    }

    /// Override automatic hover, long-press and keyboard visibility.
    pub fn visible(mut self, visible: bool) -> Self {
        self.visible = Some(visible);
        self
    }

    pub fn caret(mut self, enabled: bool) -> Self {
        self.caret = enabled;
        self
    }

    pub fn spacing(mut self, gap: f32) -> Self {
        self.gap = gap.max(0.);
        self
    }

    pub fn max_width(mut self, width: f32) -> Self {
        self.max_width = width.max(1.);
        self
    }

    pub fn container_color(mut self, color: Color32) -> Self {
        self.container = Some(color);
        self
    }

    pub fn content_color(mut self, color: Color32) -> Self {
        self.content = Some(color);
        self
    }

    pub fn show(self, ui: &mut Ui, anchor: impl FnOnce(&mut Ui) -> Response) -> Response {
        let response = anchor(ui);
        self.attach(ui, &response);
        response
    }

    /// Attach to an existing response. Returns the tooltip bounds while visible.
    pub fn attach(self, ui: &Ui, anchor: &Response) -> Option<Rect> {
        let ctx = ui.ctx();
        let id = anchor.id.with("miuix_tooltip");
        let owner = Id::new(("miuix_active_tooltip", ctx.viewport_id()));
        let (touch, pressed, focused) =
            ctx.input(|i| (i.any_touches(), i.pointer.any_pressed(), i.focused));
        let over = (anchor.hovered() && !touch) || anchor.has_focus();
        let mut trigger = ctx.data(|d| d.get_temp::<Trigger>(id)).unwrap_or_default();
        if self.enabled && (anchor.long_touched() || (over && !trigger.over)) {
            trigger.visible = true;
            trigger.touch = anchor.long_touched();
            ctx.data_mut(|d| d.insert_temp(owner, id));
        }
        trigger.over = over;
        if trigger.visible
            && (!self.enabled
                || !focused
                || (!self.persistent && !over && !trigger.touch)
                || (pressed && !anchor.contains_pointer())
                || ctx.data(|d| d.get_temp::<Id>(owner)) != Some(id)
                || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)))
        {
            trigger.visible = false;
        }
        ctx.data_mut(|d| d.insert_temp(id, trigger));
        let visible = self.visible.unwrap_or(trigger.visible) && ui.is_rect_visible(anchor.rect);
        let seconds = if ui.style().animation_time <= 0. {
            0.
        } else if visible {
            0.15
        } else {
            0.1
        };
        let alpha = ctx.animate_bool_with_time(id.with("opacity"), visible, seconds);
        if alpha <= 0. || self.text.is_empty() {
            return None;
        }

        let layer = LayerId::new(Order::Tooltip, id);
        let mut painter = ctx.layer_painter(layer);
        painter.set_opacity(alpha);
        let palette = Palette::of(ui);
        let bg = self.container.unwrap_or(palette.on_secondary_variant);
        let ink = self.content.unwrap_or(palette.secondary_variant);
        let screen = ctx.screen_rect();
        let max_width = self.max_width.min(screen.width());
        let pad = vec2(12_f32.min(max_width * 0.25), 8.);
        let mut job = egui::text::LayoutJob::simple(
            self.text.to_owned(),
            FontId::proportional(14.),
            ink,
            (max_width - 2. * pad.x).max(1.),
        );
        job.wrap.max_rows = 2;
        let text = painter.layout_job(job);
        let mut size = (text.size() + 2. * pad).min(screen.size());
        let caret = self.caret
            && size.x >= 40.
            && matches!(
                self.position,
                TooltipAnchorPosition::Above | TooltipAnchorPosition::Below
            );
        if caret {
            size.y = (size.y + 8.).min(screen.height());
        }
        let (bounds, side) = self.position.place(
            anchor.rect,
            screen,
            size,
            self.gap,
            ui.layout().prefer_right_to_left(),
        );
        let mut body = bounds;
        if caret && bounds.height() > 8. {
            let x = anchor
                .rect
                .center()
                .x
                .clamp(bounds.left() + 20., bounds.right() - 20.);
            let (tip, base) = if side == TooltipAnchorPosition::Below {
                body.min.y += 8.;
                (bounds.top(), body.top() + 1.)
            } else {
                body.max.y -= 8.;
                (bounds.bottom(), body.bottom() - 1.)
            };
            painter.add(Shape::convex_polygon(
                vec![pos2(x, tip), pos2(x - 8., base), pos2(x + 8., base)],
                bg,
                Stroke::NONE,
            ));
        }
        painter.add(shadow(body, 12., 10., 26));
        painter.add(squircle_shape(body, 12., bg));
        painter
            .with_clip_rect(body)
            .galley(body.min + pad, text, ink);
        if alpha < 1. {
            let scale = 0.9 + alpha * 0.1;
            ctx.transform_layer_shapes(
                layer,
                egui::emath::TSTransform::new(bounds.center().to_vec2() * (1. - scale), scale),
            );
        }
        Some(bounds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TooltipAnchorPosition::*;

    #[test]
    fn tooltip_flips_and_clamps_in_both_directions() {
        let screen = Rect::from_min_size(pos2(0., 0.), vec2(300., 200.));
        let anchor = Rect::from_min_size(pos2(270., 172.), vec2(24., 24.));
        let size = vec2(96., 40.);
        let (r, side) = Below.place(anchor, screen, size, 8., false);
        assert_eq!(side, Above);
        assert_eq!(r.right_bottom(), pos2(300., 164.));
        assert_eq!(Right.place(anchor, screen, size, 8., false).1, Left);
        let center = Rect::from_center_size(screen.center(), vec2(20., 20.));
        assert_eq!(Start.place(center, screen, size, 8., true).1, Right);
        assert_eq!(Start.place(center, screen, size, 8., false).1, Left);
    }

    #[test]
    fn toolbar_reserves_outer_padding_and_a_pixel_rounded_divider_around_the_hit_rect() {
        for ppp in [1., 1.75, 2., 3.] {
            let ctx = Context::default();
            ctx.set_pixels_per_point(ppp);
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| {
                        ui.spacing_mut().interact_size.y = 18.;
                        for vertical in [false, true] {
                            for divider in [false, true] {
                                let bar = FloatingToolbar::new()
                                    .vertical(vertical)
                                    .show_divider(divider)
                                    .show(ui, |ui| {
                                        ui.add(crate::IconButton::symbol(
                                            crate::Symbol::Edit,
                                            "Edit",
                                        ))
                                    });
                                let hit = bar.inner.interact_rect;
                                assert_eq!(hit.size(), Vec2::splat(40.));
                                let inset = if divider {
                                    (0.75 * ppp).round() / ppp
                                } else {
                                    0.
                                };
                                let perimeter = vec2(12., 8.) + Vec2::splat(inset);
                                assert!(
                                    (hit.min - bar.response.rect.min - perimeter).length() < 0.03
                                );
                                assert!(
                                    (bar.response.rect.max - hit.max - perimeter).length() < 0.03
                                );
                            }
                        }
                    });
            });
        }
    }

    #[test]
    fn toolbar_direction_and_surface_color_are_local() {
        let ctx = Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let original = ui.visuals().override_text_color;
                let out = Surface::new().content_color(Color32::RED).show(ui, |ui| {
                    assert_eq!(ui.visuals().override_text_color, Some(Color32::RED));
                    42
                });
                assert_eq!(out.inner, 42);
                assert_eq!(original, ui.visuals().override_text_color);
                for vertical in [false, true] {
                    let (a, b) = FloatingToolbar::new()
                        .vertical(vertical)
                        .show(ui, |ui| {
                            let (_, a) = ui.allocate_space(Vec2::splat(32.));
                            let (_, b) = ui.allocate_space(Vec2::splat(32.));
                            (a, b)
                        })
                        .inner;
                    let delta = b.min - a.min;
                    assert_eq!(
                        delta,
                        if vertical {
                            vec2(0., 32.)
                        } else {
                            vec2(32., 0.)
                        }
                    );
                }
            });
        });
    }
}
