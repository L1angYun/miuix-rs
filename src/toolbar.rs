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

use crate::{Palette, Squircle, press_feedback::PressFeedbackType};
use egui::emath::GuiRounding;
use egui::{
    Align2, Area, Color32, Context, CursorIcon, Frame, Id, InnerResponse, Margin, Order, Rect,
    Sense, Shape, Stroke, Ui, UiBuilder, Vec2, vec2,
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum SurfaceKind {
    Plain,
    Card,
    Toolbar,
}

/// A content-sized surface. The default is rectangular, with no border or shadow.
/// A clickable surface reports activation in the returned `response`.
#[derive(Clone, Copy, Debug)]
#[must_use = "Call show to lay out the surface"]
pub struct Surface {
    color: Option<Color32>,
    content_color: Option<Color32>,
    radius: f32,
    corners: Option<Squircle>,
    border: Option<Stroke>,
    blur: f32,
    padding: Margin,
    clickable: bool,
    indication: bool,
    indication_style: Option<crate::MiuixIndication>,
    feedback: crate::PressFeedback,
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
            corners: None,
            border: None,
            blur: 0.,
            padding: Margin::ZERO,
            clickable: false,
            indication: true,
            indication_style: None,
            feedback: crate::PressFeedback::new(PressFeedbackType::None),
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

    /// Use the same corner geometry for the fill, clip, indication and border.
    pub fn squircle_enabled(mut self, enabled: bool) -> Self {
        self.corners = Some(Squircle::new(enabled));
        self
    }

    /// A width of zero requests one physical pixel. Negative widths hide the border.
    pub fn border(mut self, border: impl Into<Stroke>) -> Self {
        self.border = Some(border.into());
        self
    }

    pub fn shadow_elevation(mut self, elevation: f32) -> Self {
        self.blur = elevation.max(0.) * 2.5;
        self
    }

    pub fn padding(self, padding: Vec2) -> Self {
        self.inside_margin(margin(padding))
    }

    pub(crate) fn inside_margin(mut self, padding: Margin) -> Self {
        self.padding = padding;
        self
    }

    pub fn clickable(mut self, clickable: bool) -> Self {
        self.clickable = clickable;
        self
    }

    /// Control the hover, focus and press tint independently of click handling.
    pub fn show_indication(mut self, enabled: bool) -> Self {
        self.indication = enabled;
        self
    }

    /// Alias for [Self::show_indication] matching the tab row and breadcrumb API.
    pub fn indication(self, enabled: bool) -> Self {
        self.show_indication(enabled)
    }

    /// Override the press, hover and focus tint. Pass `None` to follow the
    /// local theme again. [Self::show_indication] controls visibility even
    /// when a style is supplied.
    pub fn indication_style(mut self, style: impl Into<Option<crate::MiuixIndication>>) -> Self {
        self.indication_style = style.into();
        self
    }

    /// Enable press tracking and transform the entire surface, including its
    /// shadow, border and child widgets. Use `clickable(true)` to also show tint.
    pub fn press_feedback(self, feedback: PressFeedbackType) -> Self {
        self.press_feedback_with(crate::PressFeedback::new(feedback))
    }

    /// Set a custom scale or tilt and spring. Click behavior follows [Self::press_feedback].
    pub fn press_feedback_with(mut self, feedback: crate::PressFeedback) -> Self {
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
        self.paint(ui, SurfaceKind::Plain, content)
    }

    pub(crate) fn show_card<R>(
        self,
        ui: &mut Ui,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        self.paint(ui, SurfaceKind::Card, content)
    }

    fn paint<R>(
        self,
        ui: &mut Ui,
        kind: SurfaceKind,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        let p = Palette::of(ui);
        // Card resolves short and long actions itself. Its external hold
        // may animate the surface without making it a keyboard target.
        let interactive = self.clickable
            || (kind != SurfaceKind::Card && self.feedback.kind != PressFeedbackType::None);
        let sense = if interactive {
            Sense::click()
        } else if kind == SurfaceKind::Toolbar {
            // Consume taps on the background without adding an empty tab stop.
            Sense::CLICK
        } else {
            Sense::hover()
        };
        // Register before the child controls, so their own clicks take precedence.
        let mut builder = UiBuilder::new()
            .sense(sense)
            .ui_stack_info(crate::text::content_scope());
        if !self.enabled {
            builder = builder.disabled();
        }
        let base = ui.painter().add(Shape::Noop);
        let mut out = ui.scope_builder(builder, |ui| {
            ui.visuals_mut().override_text_color = Some(self.content_color.unwrap_or(p.on_surface));
            if interactive {
                // Plain captions belong to the press target. Explicitly
                // selectable labels and other child controls still win clicks.
                ui.style_mut().interaction.selectable_labels = false;
            }
            Frame::NONE
                .inner_margin(self.padding)
                .show(ui, content)
                .inner
        });
        if kind == SurfaceKind::Card {
            crate::controls::cancel_press(ui, &mut out.response);
        }
        // Compose places a card at integer pixel bounds. egui rounds layout
        // to 1/32 point instead, so translating a card by an integer number
        // of pixels can still change the coverage of its antialiased rim.
        // Align the painted contour and clip together, keeping layout and
        // input bounds unchanged, including for fractional scroll offsets.
        let mut rect = out.response.rect;
        if kind == SurfaceKind::Card
            && ui.is_rect_visible(rect)
            && crate::typography::uses_platform_metrics(ui)
        {
            let aligned = rect.round_to_pixels(ui.pixels_per_point());
            if aligned.is_positive() {
                rect = aligned;
            }
        }
        let corners = self.corners.unwrap_or_else(|| Squircle::of(ui));
        let path = corners.points(rect, self.radius);
        crate::material::clip::surface(ui, base, rect, &path);
        if !rect.is_positive() || !ui.is_rect_visible(rect) {
            return out;
        }
        let mut layers = Vec::with_capacity(3);
        if self.blur > 0. {
            layers.push(shadow(rect, self.radius, self.blur, 26));
        }
        layers.push(Shape::convex_polygon(
            path,
            self.color.unwrap_or(p.surface),
            Stroke::NONE,
        ));
        if self.clickable && self.indication {
            let tint = crate::actions::Indication::overlay_with_style(
                ui,
                &out.response,
                self.held,
                p,
                self.indication_style,
            );
            if tint != Color32::TRANSPARENT {
                layers.push(Shape::convex_polygon(
                    corners.points(rect, self.radius),
                    tint,
                    Stroke::NONE,
                ));
            }
        }
        if interactive && out.response.enabled() {
            out.response = out.response.on_hover_cursor(CursorIcon::PointingHand);
        }
        ui.painter().set(base, Shape::Vec(layers));
        if let Some(mut stroke) = self.border
            && stroke.width >= 0.
        {
            let density = ui.pixels_per_point();
            stroke.width = (stroke.width * density).ceil().max(1.) / density;
            if stroke.width * 2. >= rect.width().min(rect.height()) {
                ui.painter().add(Shape::convex_polygon(
                    corners.points(rect, self.radius),
                    stroke.color,
                    Stroke::NONE,
                ));
            } else if corners.enabled() && self.radius > 0. {
                // Surface.kt clips a double-width stroke to the original
                // contour, even when the inset would erase a small corner.
                crate::geometry::squircle_border(ui.painter(), rect, self.radius, stroke);
            } else {
                let half = stroke.width * 0.5;
                let path = corners.points(rect.shrink(half), (self.radius - half).max(0.));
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
                    self.surface.paint(ui, SurfaceKind::Toolbar, |ui| {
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
                ui.painter().set(
                    base,
                    Squircle::of(ui).shape(outer, self.surface.radius, p.divider),
                );
                result.inner
            })
    }

    pub fn show_at<R>(
        mut self,
        ctx: &Context,
        id: impl Hash,
        anchor: Align2,
        offset: Vec2,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        // FloatingToolbar.kt places outside padding before its tap handler.
        // Keep the reserved space out of the foreground area's hit map.
        let padding = margin(self.outside).sum() * 0.5;
        self.outside = Vec2::ZERO;
        let mut out = Area::new(Id::new(("miuix_toolbar", id)))
            .order(Order::Foreground)
            .anchor(anchor, offset - anchor.to_sign() * padding)
            // The anchored area's default click target would precede the actions in tab order.
            .sense(Sense::CLICK)
            .show(ctx, |ui| self.show(ui, content).inner);
        out.response.rect = out.response.rect.expand2(padding);
        out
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

mod tooltip;
pub use tooltip::{
    RichTooltipBox, RichTooltipColors, TooltipBox, TooltipPosition, TooltipPriority, TooltipState,
};

#[cfg(test)]
mod tests {
    use super::*;
    use TooltipAnchorPosition::*;
    use egui::pos2;

    #[test]
    fn platform_card_rim_translates_by_whole_pixels_after_reflow() {
        let density = 1.75;
        for platform in [false, true] {
            let ctx = crate::typography::test_metrics_context(platform);
            let render = |y: f32| {
                let mut layout = Rect::NOTHING;
                let mut input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(420., 800.))),
                    ..Default::default()
                };
                input
                    .viewports
                    .get_mut(&input.viewport_id)
                    .unwrap()
                    .native_pixels_per_point = Some(density);
                let out = ctx.run(input, |ctx| {
                    egui::CentralPanel::default()
                        .frame(Frame::NONE)
                        .show(ctx, |ui| {
                            ui.add_space(y / density);
                            layout = crate::Card::new()
                                .color(Color32::RED)
                                .show(ui, |ui| ui.set_min_height(168.))
                                .response
                                .rect;
                        });
                });
                let points = out
                    .shapes
                    .into_iter()
                    .find_map(|item| {
                        let Shape::Vec(layers) = item.shape else {
                            return None;
                        };
                        match layers.into_iter().next()? {
                            Shape::Path(path) if path.fill == Color32::RED => Some(path.points),
                            _ => None,
                        }
                    })
                    .expect("card background");
                let bounds = Rect::from_points(&points);
                if platform {
                    assert_eq!(bounds, layout.round_to_pixels(density));
                } else {
                    assert_eq!(bounds, layout);
                }
                points
            };
            let baseline = render(591.);
            for dy in [-67., 67.] {
                let shifted = render(591. + dy);
                if platform {
                    assert_eq!(shifted.len(), baseline.len());
                    for (a, b) in baseline.iter().zip(shifted) {
                        assert_eq!(a.x, b.x);
                        assert!(((b.y - a.y) * density - dy).abs() < 0.0002);
                    }
                }
            }
        }
    }

    #[test]
    fn small_smooth_surface_keeps_its_outer_corners_with_a_wide_border() {
        let ctx = Context::default();
        ctx.tessellation_options_mut(|o| o.feathering = false);
        let mut rect = Rect::NOTHING;
        let out = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                for width in [-1., 4.] {
                    rect = Surface::new()
                        .corner_radius(2.)
                        .border((width, Color32::RED))
                        .show(ui, |ui| ui.set_min_size(vec2(40., 10.)))
                        .response
                        .rect;
                }
            });
        });
        let mut borders = out.shapes.iter().filter_map(|s| match &s.shape {
            Shape::Mesh(m) if m.vertices.iter().any(|v| v.color == Color32::RED) => Some(m),
            _ => None,
        });
        let border = borders.next().unwrap();
        assert!(borders.next().is_none());
        assert_eq!(border.calc_bounds(), rect);
        assert!(
            border
                .vertices
                .iter()
                .all(|v| v.pos.distance(rect.min) > 0.5)
        );
        assert!(border.vertices.iter().any(|v| v.pos.y == rect.top() + 4.));
    }

    #[test]
    fn floating_toolbar_consumes_its_body_but_not_the_margin() {
        use egui::{Event, Modifiers, PointerButton, Pos2, RawInput};

        let ctx = Context::default();
        let frame = |events| {
            let mut clicked = false;
            let mut hit = Rect::NOTHING;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(320., 240.))),
                events,
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| {
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| {
                        clicked |= ui
                            .interact(ui.max_rect(), Id::new("page"), Sense::click())
                            .clicked();
                    });
                let tools = FloatingToolbar::new()
                    .outside_padding(Vec2::splat(24.))
                    .show_at(ctx, "actions", Align2::RIGHT_BOTTOM, Vec2::ZERO, |ui| {
                        ui.allocate_space(vec2(110., 40.));
                    });
                hit = tools.response.interact_rect;
                assert_eq!(tools.response.rect, hit.expand(24.));
            });
            (clicked, hit)
        };
        frame(vec![]);
        let (_, hit) = frame(vec![]);
        assert_eq!(hit.right_bottom(), pos2(296., 216.));
        for (pos, through) in [
            (hit.center(), false),
            (hit.right_center() + vec2(12., 0.), true),
        ] {
            let button = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            frame(vec![Event::PointerMoved(pos), button(true)]);
            assert_eq!(frame(vec![button(false)]).0, through);
        }
    }

    #[test]
    fn tab_reaches_enabled_toolbar_actions_without_stopping_on_the_background() {
        use crate::{GlassFloatingToolbar, IconButton, Symbol};
        use egui::{Event, Key, Modifiers, RawInput};

        let key = |key| {
            [true, false]
                .map(|pressed| Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
                .to_vec()
        };
        let actions = |ui: &mut Ui| {
            ui.add_enabled(false, IconButton::symbol(Symbol::Delete, "Delete"));
            [Symbol::Edit, Symbol::More].map(|icon| {
                let button = ui.add(IconButton::symbol(icon, icon.name()));
                (button.has_focus(), button.clicked())
            })
        };
        for (glass, anchored) in [(true, false), (false, false), (false, true)] {
            let ctx = Context::default();
            let frame = |events| {
                let mut state = None;
                let input = RawInput {
                    events,
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let bar = if anchored {
                            FloatingToolbar::new().show_at(
                                ctx,
                                "tools",
                                Align2::CENTER_CENTER,
                                Vec2::ZERO,
                                actions,
                            )
                        } else if glass {
                            GlassFloatingToolbar::new().show(ui, actions)
                        } else {
                            FloatingToolbar::new().show(ui, actions)
                        };
                        assert!(!bar.response.clicked());
                        state = Some(bar.inner);
                    });
                });
                state.unwrap()
            };
            frame(vec![]); // Allow the anchored area to size itself.
            assert_eq!(frame(key(Key::Tab)), [(true, false), (false, false)]);
            assert_eq!(frame(key(Key::Enter)), [(true, true), (false, false)]);
            assert_eq!(frame(key(Key::Tab)), [(false, false), (true, false)]);
            assert_eq!(frame(key(Key::Space)), [(false, false), (true, true)]);
        }
    }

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
