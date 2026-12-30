// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the Apache-2.0 basic/Tooltip.kt.

use super::{TooltipAnchorPosition, shadow};
use crate::{
    Colors, SafeInsets, Text, TextOverflow, geometry::squircle_shape, typography::TextStyles,
};
use egui::{
    Align, Area, Button, Color32, InnerResponse, LayerId, Layout, Order, Pos2, Rect, Response,
    ScrollArea, Sense, Shape, Stroke, Ui, UiBuilder, Vec2, WidgetInfo, WidgetType,
    emath::TSTransform, pos2, vec2,
};

mod state;
use state::Runtime;
pub use state::{TooltipPriority, TooltipState};

#[cfg(test)]
mod position_tests;
#[cfg(test)]
mod tests;

/// A brief inverse-surface label. The returned anchor response remains usable.
pub type TooltipBox<'a> = AnchoredTooltip<'a, false>;

/// A persistent, focusable tooltip. Its action dismisses the popup after the
/// callback runs. Custom bodies can request dismissal with `ui.close()`.
pub type RichTooltipBox<'a> = AnchoredTooltip<'a, true>;

/// Inputs to a tooltip position provider, in logical screen coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TooltipPosition {
    /// Anchor after the owner's layer transform.
    pub anchor: Rect,
    /// Full viewport, including its origin.
    pub window: Rect,
    /// Available rectangle after system, frame and explicit safe insets.
    pub bounds: Rect,
    /// Measured size including padding and caret, before animation.
    pub size: Vec2,
    /// Reading direction of the anchor's UI.
    pub rtl: bool,
    /// Anchor spacing rounded to a physical pixel.
    pub gap: f32,
    /// Preferred side used by [Self::default_position].
    pub positioning: TooltipAnchorPosition,
}

impl TooltipPosition {
    /// Prefer the requested side, flipping if only the opposite side fits.
    pub fn default_position(self) -> Pos2 {
        self.positioning
            .place(self.anchor, self.bounds, self.size, self.gap, self.rtl)
            .0
            .min
    }

    fn resolve(self, provider: Option<Provider<'_>>) -> Rect {
        let mut pos = provider
            .map(|f| (f.0)(self))
            .filter(|p| p.is_finite())
            .unwrap_or_else(|| self.default_position());
        // constrainTooltipPosition delegates unchanged in an ordinary window.
        if provider.is_some() && self.bounds != self.window {
            pos = pos.clamp(
                self.bounds.min,
                (self.bounds.max - self.size).max(self.bounds.min),
            );
        }
        Rect::from_min_size(pos, self.size)
    }
}

#[derive(Clone, Copy)]
struct Provider<'a>(&'a dyn Fn(TooltipPosition) -> Pos2);

impl std::fmt::Debug for Provider<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TooltipPositionProvider")
    }
}

/// The four content roles of a rich tooltip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RichTooltipColors {
    pub container_color: Color32,
    pub content_color: Color32,
    pub title_content_color: Color32,
    pub action_content_color: Color32,
}

impl RichTooltipColors {
    pub fn of(ui: &Ui) -> Self {
        let c = Colors::of(ui);
        Self {
            container_color: c.surface_container,
            content_color: c.on_surface_container_variant,
            title_content_color: c.on_surface_container,
            action_content_color: c.primary,
        }
    }
}

/// Shared builder for [TooltipBox] and [RichTooltipBox].
#[derive(Clone, Copy, Debug)]
#[must_use = "Call show or attach to anchor the tooltip"]
pub struct AnchoredTooltip<'a, const RICH: bool> {
    text: &'a str,
    title: Option<&'a str>,
    action: Option<&'a str>,
    position: TooltipAnchorPosition,
    provider: Option<Provider<'a>>,
    state: Option<TooltipState>,
    enabled: bool,
    persistent: bool,
    focusable: bool,
    caret: bool,
    gap: f32,
    max_width: f32,
    radius: f32,
    margin: Vec2,
    safe_insets: SafeInsets,
    container: Option<Color32>,
    content: Option<Color32>,
    colors: Option<RichTooltipColors>,
    visible: Option<bool>,
}

impl<'a> RichTooltipBox<'a> {
    pub fn title(mut self, title: &'a str) -> Self {
        self.title = Some(title);
        self
    }

    pub fn action_text(mut self, text: &'a str) -> Self {
        self.action = Some(text);
        self
    }

    pub fn colors(mut self, colors: RichTooltipColors) -> Self {
        self.colors = Some(colors);
        self
    }

    /// Run `on_action` before dismissing the built-in text action.
    pub fn attach_with_action(
        self,
        ui: &Ui,
        anchor: &Response,
        on_action: impl FnOnce(),
    ) -> Option<Rect> {
        self.display(ui, anchor, false, |ui, ink| self.label(ui, ink), on_action)
            .map(|out| out.response.rect)
    }
}

impl<'a, const RICH: bool> AnchoredTooltip<'a, RICH> {
    pub fn new(text: &'a str) -> Self {
        Self {
            text,
            title: None,
            action: None,
            position: TooltipAnchorPosition::Below,
            provider: None,
            state: None,
            enabled: true,
            persistent: RICH,
            focusable: RICH,
            caret: false,
            gap: 8.,
            max_width: if RICH { 320. } else { 200. },
            radius: if RICH { 16. } else { 12. },
            margin: if RICH {
                Vec2::splat(16.)
            } else {
                vec2(12., 8.)
            },
            safe_insets: SafeInsets::default(),
            container: None,
            content: None,
            colors: None,
            visible: None,
        }
    }

    pub fn positioning(mut self, position: TooltipAnchorPosition) -> Self {
        self.position = position;
        self
    }

    /// Provide the top-left corner once per layout pass after measurement.
    /// The callback receives the full window and the safe bounds. When
    /// insets are present, the result is clamped to those bounds. Non-finite
    /// results fall back to [Self::positioning].
    ///
    /// ```
    /// fn hint(ui: &egui::Ui, anchor: &egui::Response) {
    ///     miuix::TooltipBox::new("Saved")
    ///         .position_provider(&|p| p.anchor.right_bottom() + egui::vec2(p.gap, p.gap))
    ///         .attach(ui, anchor);
    /// }
    /// ```
    pub fn position_provider(mut self, provider: &'a dyn Fn(TooltipPosition) -> Pos2) -> Self {
        self.provider = Some(Provider(provider));
        self
    }

    /// Enable keyboard, hover and long-touch triggers. Explicit state requests
    /// still work when automatic triggers are disabled.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn persistent(mut self, persistent: bool) -> Self {
        self.persistent = persistent;
        self
    }

    pub fn focusable(mut self, focusable: bool) -> Self {
        self.focusable = focusable;
        self
    }

    /// Override automatic triggers. Changing to true requests ownership once.
    /// Toggle off and on again to reopen after dismissal.
    pub fn visible(mut self, visible: bool) -> Self {
        self.visible = Some(visible);
        self
    }

    pub fn state(mut self, state: TooltipState) -> Self {
        self.state = Some(state);
        self
    }

    /// Reserve additional edges in egui points, e.g. an overlay keyboard.
    /// Each edge is combined by maximum with [crate::WindowInsets] and
    /// [crate::WindowComponentFrame]. A resized viewport already excludes its keyboard.
    pub fn safe_insets(mut self, insets: SafeInsets) -> Self {
        self.safe_insets = insets;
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

    pub fn corner_radius(mut self, radius: f32) -> Self {
        self.radius = radius.max(0.);
        self
    }

    pub fn inside_margin(mut self, padding: Vec2) -> Self {
        self.margin = padding.max(Vec2::ZERO);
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

    /// Returns the positioned popup bounds, including its animated exit.
    pub fn attach(self, ui: &Ui, anchor: &Response) -> Option<Rect> {
        self.display(ui, anchor, false, |ui, ink| self.label(ui, ink), || {})
            .map(|out| out.response.rect)
    }

    /// Replace the body with arbitrary egui widgets. Set `focusable(true)`
    /// and `persistent(true)` for interactive plain tooltips.
    pub fn attach_with<R>(
        self,
        ui: &Ui,
        anchor: &Response,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> Option<InnerResponse<R>> {
        self.display(ui, anchor, true, |ui, _| content(ui), || {})
    }

    fn label(self, ui: &mut Ui, ink: Color32) {
        let text = Text::new(self.text)
            .style(TextStyles::of(ui).body2)
            .color(ink);
        if RICH {
            ui.add(text);
        } else {
            ui.add(text.max_lines(2).overflow(TextOverflow::Ellipsis));
        }
    }

    fn display<R>(
        self,
        ui: &Ui,
        anchor: &Response,
        custom: bool,
        content: impl FnOnce(&mut Ui, Color32) -> R,
        on_action: impl FnOnce(),
    ) -> Option<InnerResponse<R>> {
        let ctx = ui.ctx();
        let id = self
            .state
            .unwrap_or_else(|| TooltipState::for_anchor(anchor))
            .key(ctx);
        let window = ctx.screen_rect();
        // The popup has its own window-relative layout even when the anchor's
        // ancestors have already consumed the system bars and display cutout.
        let mut safe = crate::WindowInsets::safe_insets(ui)
            .apply(window)
            .intersect(self.safe_insets.apply(window));
        if let Some(frame) = crate::WindowComponentFrame::of(ui) {
            safe = safe.intersect(frame.bounds(window));
        }
        let available =
            (custom || !self.text.is_empty() || self.title.is_some() || self.action.is_some())
                && ui.is_rect_visible(anchor.rect)
                && ctx.memory(|m| m.top_modal_layer().is_none_or(|top| top == anchor.layer_id))
                && safe.is_positive();
        let mut anchor = anchor.clone();
        if let Some(transform) = ctx.layer_transform_to_global(anchor.layer_id) {
            anchor.rect = transform * anchor.rect;
        }
        let mut state = Runtime::load(ctx, id);
        if !state.update(ui, id, &anchor, &self, available) {
            state.save(ctx, id);
            return None;
        }
        let mut colors = self.colors.unwrap_or_else(|| RichTooltipColors::of(ui));
        if !RICH {
            let scheme = Colors::of(ui);
            colors.container_color = scheme.on_secondary_variant;
            colors.content_color = scheme.secondary_variant;
        }
        colors.container_color = self.container.unwrap_or(colors.container_color);
        colors.content_color = self.content.unwrap_or(colors.content_color);

        let limit = safe.size().min(vec2(self.max_width, f32::INFINITY));
        let gap = (self.gap * ui.pixels_per_point()).round() / ui.pixels_per_point();
        let estimate = if state.size == Vec2::ZERO {
            vec2(limit.x, 40.).min(limit)
        } else {
            state.size.min(limit)
        };
        let layer = LayerId::new(Order::Tooltip, id);
        let active = state.open() && self.focusable;
        let measured = Area::new(id)
            .order(layer.order)
            // Area clips children before the layer is moved. Measuring at a
            // position based on the previous size can cut off newly wrapped
            // rows when the viewport shrinks and the popup changes sides.
            .fixed_pos(safe.min)
            .default_size(estimate)
            .constrain_to(safe)
            .interactable(active)
            .movable(false)
            .sense(if active {
                Sense::click() - Sense::focusable_noninteractive()
            } else {
                Sense::hover()
            })
            .fade_in(false)
            .show(ctx, |popup| {
                if !active {
                    popup.disable();
                }
                // Disabled widgets still have access to Ui::input_mut. Keep
                // a custom body from consuming the next layer's events while
                // fading out, or restoring a focus target it no longer owns.
                let _input = (custom && !active).then(|| {
                    if let Some(id) = ctx.memory(|m| m.focused())
                        && ctx.read_response(id).is_some_and(|r| r.layer_id == layer)
                    {
                        ctx.memory_mut(|m| m.surrender_focus(id));
                    }
                    crate::list_popup::isolate_input(ctx)
                });
                popup.set_opacity(state.alpha() * ui.opacity());
                // Area starts a new Ui stack. Carry the anchor's text scale
                // across that boundary for both built-in and custom content.
                TextStyles::of(ui)
                    .scope(popup, |popup| {
                        self.surface(popup, ui, limit, colors, content, on_action)
                    })
                    .inner
            });
        let (inner, scroll, background) = measured.inner;
        state.scroll = Some(scroll);
        let mut out = InnerResponse {
            inner,
            response: measured.response,
        };
        out.response
            .widget_info(|| WidgetInfo::labeled(WidgetType::Other, active, "Tooltip"));
        state.size = out.response.rect.size().min(limit);
        if (estimate - state.size).length_sq() > 0.01 {
            ctx.request_repaint();
        }
        let target = TooltipPosition {
            anchor: anchor.rect,
            window,
            bounds: safe,
            size: state.size,
            rtl: crate::controls::reading_rtl(ui),
            gap,
            positioning: self.position,
        }
        .resolve(self.provider);
        let shift = target.min - out.response.rect.min;
        background.paint(
            anchor.rect.center().x - shift.x,
            safe.translate(-shift),
            self.radius,
            colors.container_color,
        );
        let scale = state.scale();
        // Use an input-aware layer transform so the action and its visible
        // hit target track the same center throughout the scale transition.
        let transform = TSTransform::new(
            target.center().to_vec2() - out.response.rect.center().to_vec2() * scale,
            scale,
        );
        if active {
            // A focused editor emitted screen coordinates while measuring,
            // before this pass resolved the anchor and the animation scale.
            let recorded = ctx.layer_transform_to_global(layer).unwrap_or_default();
            crate::input::transform::replay_ime(ctx, layer, recorded, transform);
        }
        state.bounds = Some(transform * out.response.rect);
        out.response.rect = target;
        out.response.interact_rect = target;
        if active {
            state.remember_focus(ctx, layer);
            if out.response.should_close() {
                state.restore_focus(&anchor);
                state.close_after_layout(ui);
            }
        }
        let input_transform = if state.open() {
            transform
        } else {
            // egui tests layer occlusion before discarding disabled widgets.
            // Keep the exit at its painted position, but put the hit map used
            // by the next pass outside this viewport's pointer search radius.
            let dx = window.width() * 2. + ctx.style().interaction.interact_radius;
            let hidden = TSTransform::from_translation(vec2(dx, 0.));
            ctx.transform_layer_shapes(layer, hidden.inverse() * transform);
            hidden
        };
        ctx.set_transform_layer(layer, input_transform);
        state.save(ctx, id);
        Some(out)
    }

    fn surface<R>(
        self,
        ui: &mut Ui,
        owner: &Ui,
        limit: Vec2,
        colors: RichTooltipColors,
        content: impl FnOnce(&mut Ui, Color32) -> R,
        on_action: impl FnOnce(),
    ) -> (R, egui::Id, Background) {
        use TooltipAnchorPosition::{Above, Below};
        let caret = self.caret && matches!(self.position, Above | Below);
        let caret_height = if caret { 8_f32.min(limit.y) } else { 0. };
        let top = if self.position == Below {
            caret_height
        } else {
            0.
        };
        let origin = ui.max_rect().min;
        let room = limit - vec2(0., caret_height);
        let pad = self
            .margin
            .min((room - Vec2::splat(1.)).max(Vec2::ZERO) * 0.5);
        let allowed = room - 2. * pad;
        let space = Rect::from_min_size(origin + vec2(0., top) + pad, allowed);
        let bg = ui.painter().add(Shape::Noop);
        let mut inner = ui.new_child(
            UiBuilder::new()
                .ui_stack_info(crate::window::insets::overlay_info(owner))
                .max_rect(space)
                .layout(Layout::top_down(Align::Min)),
        );
        inner.shrink_clip_rect(space);
        inner.spacing_mut().item_spacing.y = 8.;
        inner.visuals_mut().override_text_color = Some(colors.content_color);
        let result = ScrollArea::vertical()
            .max_height(allowed.y)
            .min_scrolled_height(0.)
            .max_width(allowed.x)
            .show(&mut inner, |ui| {
                let styles = TextStyles::of(ui);
                if let Some(title) = self.title {
                    ui.add(
                        Text::new(title)
                            .style(styles.subtitle)
                            .color(colors.title_content_color),
                    );
                }
                let value = content(ui, colors.content_color);
                if let Some(action) = self.action {
                    let label = styles.button.layout_galley(
                        ui,
                        action,
                        colors.action_content_color,
                        (allowed.x - 24.).max(1.),
                    );
                    let size = label.size() + vec2(24., 12.);
                    let size = vec2(ui.min_rect().width().max(size.x).min(allowed.x), size.y);
                    ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().button_padding = vec2(12., 6.);
                        // Reuse the wrapped galley in the horizontal button
                        // layout, which would otherwise disable soft wrapping.
                        let action = Button::new(label)
                            .frame(true)
                            .frame_when_inactive(false)
                            .corner_radius(8);
                        if ui.add(action).clicked() {
                            on_action();
                            ui.close();
                        }
                    });
                }
                value
            });
        let body = Rect::from_min_size(
            origin + vec2(0., top),
            (inner.min_size() + 2. * pad).min(room),
        );
        let size = body.size() + vec2(0., caret_height);
        ui.set_min_size(size);
        let background = Background {
            painter: ui.painter().clone(),
            index: bg,
            body,
            caret: caret.then_some(if self.position == Below {
                (origin.y, body.top())
            } else {
                (origin.y + size.y, body.bottom())
            }),
        };
        (result.inner, result.id, background)
    }
}

// The tip points at the actual anchor even when the provider moves a
// newly measured tooltip away from its provisional area.
struct Background {
    painter: egui::Painter,
    index: egui::layers::ShapeIdx,
    body: Rect,
    caret: Option<(f32, f32)>,
}

impl Background {
    fn paint(mut self, anchor_x: f32, clip: Rect, radius: f32, color: Color32) {
        let mut shapes = vec![
            shadow(self.body, radius, 10., 26),
            squircle_shape(self.body, radius, color),
        ];
        let limit = radius + 8.;
        if let Some((tip, base)) = self.caret
            && self.body.width() >= limit * 2.
        {
            let x = anchor_x.clamp(self.body.left() + limit, self.body.right() - limit);
            shapes.push(Shape::convex_polygon(
                vec![pos2(x, tip), pos2(x - 8., base), pos2(x + 8., base)],
                color,
                Stroke::NONE,
            ));
        }
        self.painter.set_clip_rect(clip);
        self.painter.set(self.index, Shape::Vec(shapes));
    }
}

#[test]
fn tooltip_theme_crosses_the_area_boundary_and_keeps_each_text_role() {
    use crate::typography::{FontWeight, TextStyle};
    let body = "First\nSecond\nThird";
    let action = "Continue with these selected options";
    let custom = TextStyles {
        body2: TextStyle::new(18.).medium(),
        subtitle: TextStyle::new(21.),
        button: TextStyle::new(16.).bold(),
        ..TextStyles::default()
    };
    for (rich, nested) in [(false, false), (false, true), (true, false), (true, true)] {
        let ctx = egui::Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut fonts = egui::FontDefinitions::default();
        let stack = fonts.families[&egui::FontFamily::Proportional].clone();
        for weight in [FontWeight::Normal, FontWeight::Medium, FontWeight::Bold] {
            fonts.families.insert(weight.family(), stack.clone());
        }
        ctx.set_fonts(fonts);
        let draw = |ui: &mut Ui| {
            let anchor = ui.allocate_response(vec2(32., 32.), Sense::click());
            if rich {
                RichTooltipBox::new(body)
                    .title("Title")
                    .action_text(action)
                    .max_width(168.)
                    .visible(true)
                    .attach(ui, &anchor);
            } else {
                TooltipBox::new(body).visible(true).attach(ui, &anchor);
            }
        };
        let frame = || {
            ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    if nested {
                        custom.scope(ui, draw);
                    } else {
                        draw(ui);
                    }
                });
            })
        };
        let _ = frame();
        let output = frame();
        let styles = if nested {
            custom
        } else {
            TextStyles::default()
        };
        let label = |text: &str, style: TextStyle| {
            let galley = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(t) if t.galley.text() == text => Some(&t.galley),
                    _ => None,
                })
                .unwrap();
            let font = &galley.job.sections[0].format.font_id;
            assert_eq!(font.size, style.font_size);
            assert_eq!(font.family, style.font_weight.family());
            galley
        };
        let text = label(body, styles.body2);
        assert_eq!(text.rows.len(), if rich { 3 } else { 2 });
        assert_eq!(text.elided, !rich);
        if rich {
            assert_eq!(label("Title", styles.subtitle).rows.len(), 1);
            let button = label(action, styles.button);
            assert!(button.rows.len() > 1);
            assert!(!button.elided);
        }
    }
}
