// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Apache-2.0 GlassActionBar.kt and GlassFloatingToolbar.kt.

//! A contextual row of glass actions and a content-sized glass toolbar.
//!
//! ```
//! use miuix::{GlassActionBar, GlassFloatingToolbar, Symbol};
//! fn actions(ui: &mut egui::Ui) {
//!     let action = GlassActionBar::new(&["Share", "More"])
//!         .icons(&[Symbol::Share, Symbol::More]).show(ui);
//!     if action.inner == Some(0) { ui.label("Share"); }
//!     GlassFloatingToolbar::new().show(ui, |ui| {
//!         ui.horizontal(|ui| { ui.label("Options"); });
//!     });
//! }
//! ```

mod navigation_layout;
pub use navigation_layout::GlassNavigationLayout;

use crate::{Badge, EdgeStroke, GlassNavigationBar, GlassShadow, GlassSurface, Symbol};
use egui::{
    Color32, Frame, Id, InnerResponse, Margin, Painter, Rect, Sense, Shape, TextureId, Ui,
    UiBuilder, Vec2, emath::TSTransform, layers::ShapeIdx, vec2,
};

/// Host hook for rendering a fading bar as an isolated foreground layer.
/// Arguments are the parent UI, a reserved shape before the group's draws,
/// the visible bounds, and opacity. Use a blur radius of 18 × (1 − opacity).
pub type GlassBarFilter = fn(&Ui, ShapeIdx, Rect, f32);

#[derive(Clone, Copy, PartialEq)]
enum Bar {
    // The trailing button uses animateFloatAsState, independently of the
    // LaunchedEffect driving the visibility of the whole navigation group.
    Navigation,
    NavigationGroup,
    Actions,
}

#[derive(Clone, Copy)]
struct Motion {
    visible: bool,
    session: u64,
    start_frames: u8,
    start: f64,
    previous: f64,
    position: f32,
    velocity: f32,
    from: f32,
    opacity: f32,
}

impl Motion {
    fn new(visible: bool, now: f64) -> Self {
        let value = f32::from(visible);
        Self {
            visible,
            session: 0,
            start_frames: 0,
            start: now,
            previous: now,
            position: value,
            velocity: 0.,
            from: value,
            opacity: value,
        }
    }

    fn settled(self) -> bool {
        self.position == f32::from(self.visible)
            && self.opacity == self.position
            && self.velocity == 0.
    }

    fn advance(&mut self, now: f64, bar: Bar) {
        let previous = std::mem::replace(&mut self.previous, now);
        if self.settled() {
            return;
        }
        if self.start_frames != 0 {
            // The delay can expire between frames. Compare at the frame
            // clock's nanosecond precision, and never advance on a relayout.
            if now > previous && ((now - self.start) * 1e9).round() >= 0. {
                self.start_frames -= 1;
                if self.start_frames == 0 {
                    self.start = now;
                }
            }
            return;
        }
        let dt = if bar == Bar::NavigationGroup {
            // FloatSpringSpec samples the animation's total play time in
            // whole milliseconds, keeping sub-millisecond frame remainders.
            let elapsed =
                |time: f64| ((time - self.start).max(0.) * 1e9).round() as u64 / 1_000_000;
            elapsed(now).saturating_sub(elapsed(previous)) as f32 * 0.001
        } else {
            (now - previous.max(self.start)).max(0.) as f32
        };
        if dt == 0. {
            return;
        }
        // Exact unit-mass solution. Navigation is critically damped and
        // actions have the slightly underdamped 0.82 spring from GlassMotion.
        let target = f32::from(self.visible);
        let omega = std::f32::consts::TAU / 0.3;
        let decay = if bar == Bar::Actions {
            0.82 * omega
        } else {
            omega
        };
        let (s, c) = if bar != Bar::Actions {
            (dt, 1.)
        } else {
            let frequency = (omega * omega - decay * decay).sqrt();
            let (s, c) = (frequency * dt).sin_cos();
            (s / frequency, c)
        };
        let x = self.position - target;
        let v = self.velocity;
        let envelope = (-decay * dt).exp();
        self.position = target + envelope * (x * c + (v + decay * x) * s);
        self.velocity = envelope * (v * c - (omega * omega * x + decay * v) * s);
        if (self.position - target).abs() < 0.001 && self.velocity.abs() < 0.02 {
            self.position = target;
            self.velocity = 0.;
        }
        self.opacity = match bar {
            Bar::Actions => egui::lerp(
                self.from..=target,
                ((now - self.start) / 0.15).clamp(0., 1.) as f32,
            ),
            Bar::Navigation | Bar::NavigationGroup => self.position.clamp(0., 1.),
        };
    }

    fn sample(ui: &Ui, id: Id, bar: Bar, visible: bool, delay: f64) -> Self {
        let now = ui.input(|i| i.time);
        let animate = ui.style().animation_time > 0.;
        let state = ui.data_mut(|data| {
            let mut mounted = false;
            let state = data.get_temp_mut_or_insert_with(id, || {
                mounted = true;
                Self::new(visible && delay == 0., now)
            });
            state.advance(now, bar);
            if state.visible != visible {
                // A settled navigation bar starts animateTo at play time
                // zero on the next frame. GlassActionBar first publishes
                // presented.targetState to AnimatedVisibility, then starts
                // its transition on the following frame. A running reversal
                // retains the current clock and velocity. Initial placement
                // already established its transition state on mount.
                let settled = !mounted && state.settled();
                state.start_frames = match bar {
                    Bar::NavigationGroup if settled => 1,
                    Bar::Actions if settled => 2,
                    _ => 0,
                };
                // Changing the child ID cancels even a press that sees no
                // intervening move between hiding and reappearing.
                state.session = state.session.wrapping_add(1);
                state.visible = visible;
                state.from = state.opacity;
                state.start = now
                    + if visible && state.opacity == 0. && state.position == 0. {
                        delay
                    } else {
                        0.
                    };
            }
            if !animate {
                *state = Self {
                    session: state.session,
                    ..Self::new(visible, now)
                };
            }
            *state
        });
        if state.start > now {
            ui.ctx()
                .request_repaint_after_secs((state.start - now) as f32);
        } else if !state.settled() {
            ui.ctx().request_repaint();
        }
        state
    }

    fn child(
        self,
        ui: &mut Ui,
        id: Id,
        rect: Rect,
        filter: Option<GlassBarFilter>,
        layer: egui::LayerId,
    ) -> (Ui, Option<ShapeIdx>) {
        let mut child = ui.new_child(
            UiBuilder::new()
                .id_salt((id, self.session))
                // Exiting actions lose input, but their original material
                // and icon are still visible inside the fading layer.
                .ui_stack_info(crate::nav::page_stack_info(ui, self.visible))
                .max_rect(rect)
                .layer_id(layer),
        );
        if !self.visible {
            child.disable();
        }
        let slot = (filter.is_some() && self.opacity < 1. && ui.opacity() > 0. && ui.is_visible())
            .then(|| ui.painter().add(Shape::Noop));
        child.set_opacity(if slot.is_some() {
            1.
        } else {
            ui.opacity() * self.opacity
        });
        (child, slot)
    }
}

/// Animate the navigation capsule and its optional trailing action as one
/// group when replacing it with an action bar. Call this every frame, with
/// the same rectangle and ID for both directions of the transition.
pub fn glass_navigation_transition(
    ui: &mut Ui,
    id: Id,
    rect: Rect,
    visible: bool,
    texture: Option<TextureId>,
    filter: Option<GlassBarFilter>,
    content: impl FnOnce(&mut Ui),
) {
    let key = id.with("glass_navigation_transition");
    // An initially visible navigation bar must not wait for the re-entry delay.
    let delay = if ui.data(|d| d.get_temp::<Motion>(key).is_some()) {
        0.1
    } else {
        0.
    };
    let state = Motion::sample(ui, key, Bar::NavigationGroup, visible, delay);
    if state.opacity <= 0. {
        ui.skip_ahead_auto_ids(1);
        return;
    }
    let scale = 0.6 + 0.4 * state.opacity;
    if !visible {
        // The exit guard lives inside Compose's scaled graphics layer.
        // Leave the newly exposed page on either side interactive.
        let scaled = Rect::from_center_size(rect.center(), rect.size() * scale);
        ui.interact(scaled, key.with("exit"), Sense::CLICK | Sense::DRAG);
    }
    NavigationLayer {
        rect,
        texture: texture.map(NavigationBackdrop::Screen),
        filter,
        scale,
    }
    .paint(ui, key, state, content);
}

#[derive(Clone, Copy)]
enum NavigationBackdrop {
    Screen(TextureId),
    Layer(TextureId),
}

struct NavigationLayer {
    rect: Rect,
    texture: Option<NavigationBackdrop>,
    filter: Option<GlassBarFilter>,
    scale: f32,
}

impl NavigationLayer {
    fn paint<R>(
        self,
        ui: &mut Ui,
        key: Id,
        state: Motion,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> R {
        let Self {
            rect,
            texture,
            filter,
            scale,
        } = self;
        let parent = ui.layer_id();
        let ctx = ui.ctx().clone();
        let layer = egui::LayerId::new(parent.order, key.with("navigation_zoom"));
        if scale >= 1. {
            ctx.set_transform_layer(layer, TSTransform::IDENTITY);
            let (mut child, _) = state.child(ui, key, rect, None, parent);
            return content(&mut child);
        }
        // egui hit testing uses the layer transform, whereas the GPU filter
        // must composite the group's shapes inline, in the parent's draw order.
        // Nest absolute input transforms and keep only one sublayer depth.
        let local = TSTransform::new(rect.center().to_vec2() * (1. - scale), scale);
        let to_screen = ctx.layer_transform_to_global(parent).unwrap_or_default();
        let root = ctx
            .memory(|m| m.areas().parent_layer(parent))
            .unwrap_or(parent);
        ctx.set_sublayer(root, layer);
        ctx.set_transform_layer(layer, to_screen * local);
        let (mut child, slot) = state.child(ui, key, rect, filter, layer);
        child.set_clip_rect(local.inverse().mul_rect(ui.clip_rect()));
        let result = content(&mut child);
        drop(child);
        // The flattened geometry is in the parent's space. The parent
        // may itself still be scaled or translated before presentation.
        let screen = to_screen.inverse().mul_rect(ctx.screen_rect());
        let sampling = texture.map(|mode| match mode {
            NavigationBackdrop::Screen(id) => (id, screen),
            NavigationBackdrop::Layer(id) => {
                // LayerBackdrop.kt translates by the transformed local
                // origin. The source spans the unscaled layer before
                // placeRelativeWithLayer shrinks the entire action.
                let origin = local * rect.min;
                let sample = Rect::from_min_size(
                    origin + (screen.min - origin) * scale,
                    screen.size() * scale,
                );
                (id, sample)
            }
        });
        ctx.graphics_mut(|g| {
            let mut painted = std::mem::take(g.entry(layer));
            painted.transform(local);
            let target = g.entry(parent);
            for n in 0..painted.next_idx().0 {
                painted.mutate_shape(ShapeIdx(n), |clipped| {
                    let mut shape = std::mem::replace(&mut clipped.shape, Shape::Noop);
                    if let Some((texture, screen)) = sampling
                        && screen.is_positive()
                    {
                        crate::glass_dialog::align_backdrop(&mut shape, texture, screen);
                    }
                    target.add(clipped.clip_rect, shape);
                });
            }
        });
        if let Some((filter, slot)) = filter.zip(slot) {
            filter(ui, slot, local.mul_rect(rect), state.opacity);
        }
        result
    }
}

/// Each item is a button. It has no selected state and sliding from one
/// pressed button onto another cannot trigger the second action.
pub struct GlassActionBar<'a> {
    bar: GlassNavigationBar<'a>,
    icons: &'a [Symbol],
    visible: bool,
    delay: u64,
    filter: Option<GlassBarFilter>,
}

impl<'a> GlassActionBar<'a> {
    /// Centers a capsule of up to 82 points per action plus two 8-point
    /// insets, limited to 344 points. There is no default outer margin.
    pub fn new(labels: &'a [&'a str]) -> Self {
        Self {
            bar: GlassNavigationBar::actions(labels)
                .capsule_max_width(GlassNavigationBar::max_width(labels.len())),
            icons: &[],
            visible: true,
            delay: 0,
            filter: None,
        }
    }

    pub fn icons(mut self, icons: &'a [Symbol]) -> Self {
        self.icons = icons;
        self
    }
    /// Draw custom action icons using the same bounds and tint as built-in symbols.
    pub fn icon_painter(mut self, paint: impl Fn(&Painter, usize, Rect, Color32) + 'a) -> Self {
        self.icons = &[];
        self.bar = self.bar.icon_painter(move |p, index, rect, color, _| {
            paint(p, index, rect, color);
        });
        self
    }
    /// Supply a button's accessible name, including when its caption is empty.
    pub fn content_description(mut self, index: usize, description: &'a str) -> Self {
        self.bar = self.bar.content_description(index, description);
        self
    }
    /// Place a dot or short count on the icon without changing the button's width.
    pub fn badge(mut self, index: usize, badge: Badge<'a>) -> Self {
        self.bar = self.bar.badge(index, badge);
        self
    }
    /// Minimum height in points. The default is 54 and wrapped captions can grow taller.
    pub fn min_height(mut self, points: f32) -> Self {
        self.bar = self.bar.min_height(points);
        self
    }
    /// Tint icons and captions. Defaults to the theme's on-background color.
    pub fn content_color(mut self, color: Color32) -> Self {
        self.bar = self.bar.unselected_color(color);
        self
    }
    /// Fill of the pressed capsule, including its alpha.
    pub fn indicator_color(mut self, color: Color32) -> Self {
        self.bar = self.bar.indicator_pressed_color(color);
        self
    }
    /// Called once for each activation. The application owns the resulting state.
    pub fn on_action(mut self, action: impl FnMut(usize) + 'a) -> Self {
        self.bar = self.bar.on_select(action);
        self
    }
    /// Resolve the action capsule's material after layout, as in [GlassNavigationBar::effect].
    pub fn effect(mut self, effect: crate::GlassEffect<'a>) -> Self {
        self.bar = self.bar.effect(effect);
        self
    }
    pub fn backdrop_texture(mut self, texture: TextureId) -> Self {
        self.bar = self.bar.backdrop_texture(texture);
        self
    }
    pub fn default_window_insets_padding(mut self, enabled: bool) -> Self {
        self.bar = self.bar.default_window_insets_padding(enabled);
        self
    }
    pub fn horizontal_margin(mut self, points: f32) -> Self {
        self.bar = self.bar.horizontal_margin(points);
        self
    }
    /// Fade the glass surface. With a flat fallback the buttons also fade.
    pub fn surface_alpha(mut self, alpha: f32) -> Self {
        self.bar = self.bar.surface_alpha(alpha);
        self
    }
    pub fn font_scale(mut self, scale: f32) -> Self {
        self.bar = self.bar.font_scale(scale);
        self
    }
    /// Keep calling show during dismissal to animate the bar out.
    pub fn visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }
    /// Delay entry from a fully hidden state. Use 100 when replacing navigation.
    pub fn enter_delay_millis(mut self, delay: u64) -> Self {
        self.delay = delay;
        self
    }
    /// Use the theme's Middle lights with this width. Zero removes the rim.
    pub fn stroke_width(mut self, width: f32) -> Self {
        self.bar = self.bar.stroke_width(width);
        self
    }
    /// Replace the capsule's bloom stroke. Pass `None` to keep only its shadow.
    pub fn edge_stroke(mut self, stroke: impl Into<Option<EdgeStroke>>) -> Self {
        self.bar = self.bar.edge_stroke(stroke);
        self
    }
    /// Override the capsule's [floating shadow](GlassShadow::FLOAT).
    /// Pass `None` to remove the shadow independently of the rim.
    pub fn shadow_style(mut self, shadow: impl Into<Option<GlassShadow>>) -> Self {
        self.bar = self.bar.shadow_style(shadow);
        self
    }
    /// Follow the same capsule and press shape setting as the navigation bar.
    pub fn squircle_enabled(mut self, enabled: bool) -> Self {
        self.bar = self.bar.squircle_enabled(enabled);
        self
    }
    pub fn foreground_filter(mut self, filter: GlassBarFilter) -> Self {
        self.filter = Some(filter);
        self
    }

    /// Returns the last index activated this frame. Use [Self::on_action] for every activation.
    pub fn show(self, ui: &mut Ui) -> InnerResponse<Option<usize>> {
        let key = ui.next_auto_id().with("glass_actions");
        let state = if self.bar.labels.is_empty() {
            // GlassActionBar.kt returns before remember and AnimatedVisibility.
            // An empty row has no running transition or pending entry delay.
            ui.data_mut(|data| data.remove::<Motion>(key));
            None
        } else {
            let motion = Motion::sample(
                ui,
                key,
                Bar::Actions,
                self.visible,
                self.delay as f64 / 1000.,
            );
            (motion.opacity > 0.).then_some(motion)
        };
        let Some(state) = state else {
            ui.skip_ahead_auto_ids(2);
            return InnerResponse {
                inner: None,
                response: ui.interact(
                    Rect::from_min_size(ui.next_widget_position(), Vec2::ZERO),
                    key,
                    Sense::hover(),
                ),
            };
        };
        let offset = vec2(0., 15. * (1. - state.position));
        let rect = ui.available_rect_before_wrap().translate(offset);
        let (mut child, slot) = state.child(ui, key, rect, self.filter, ui.layer_id());
        let mut bar = self.bar;
        let shadow = bar.shadow;
        let icons = self.icons;
        if !icons.is_empty() {
            #[cfg(feature = "accesskit")]
            {
                bar.action_icons = icons;
            }
            bar = bar.icon_painter(move |p, i, rect, color, _| {
                if let Some(icon) = icons.get(i) {
                    icon.paint(p, rect, color);
                }
            });
        }
        let mut inner = None;
        let (response, capsule) = bar.render_with_bounds(&mut child, Some(&mut inner));
        if !self.visible && capsule.is_positive() {
            ui.interact(capsule, key.with("exit"), Sense::CLICK | Sense::DRAG);
        }
        ui.advance_cursor_after_rect(response.rect.translate(-offset));
        if let (Some(filter), Some(slot)) = (self.filter, slot)
            && capsule.is_positive()
        {
            // The host already reserves the default shadow and self-blur.
            // Include a custom shadow's full reach without enlarging hit targets.
            let mut bounds = capsule;
            if let Some(shadow) = shadow
                && shadow != GlassShadow::FLOAT
                && shadow.color.a() > 0
                && shadow.offset.is_finite()
                && shadow.radius.is_finite()
            {
                let reach = (shadow.radius / 3.).max(1. / ui.pixels_per_point());
                bounds = bounds.union(bounds.translate(shadow.offset / 3.).expand(reach));
            }
            filter(ui, slot, bounds, state.opacity);
        }
        InnerResponse { inner, response }
    }
}

/// A content-sized panel whose outer padding lies outside the glass.
pub struct GlassFloatingToolbar {
    surface: GlassSurface,
    padding: Margin,
    theme_stroke: bool,
}

impl Default for GlassFloatingToolbar {
    fn default() -> Self {
        Self::new()
    }
}

impl GlassFloatingToolbar {
    pub fn new() -> Self {
        Self {
            surface: GlassSurface::new().padding(0).corner_radius(50.),
            padding: Margin::symmetric(12, 8),
            theme_stroke: true,
        }
    }
    pub fn outside_padding(mut self, padding: Margin) -> Self {
        self.padding = padding;
        self
    }
    pub fn backdrop_texture(mut self, texture: TextureId) -> Self {
        self.surface = self.surface.backdrop_texture(texture);
        self
    }
    pub fn corner_radius(mut self, points: f32) -> Self {
        self.surface = self.surface.corner_radius(points);
        self
    }
    /// Share independent corners between the face, clipping, edge and shadow.
    pub fn shape(mut self, shape: crate::GlassShape) -> Self {
        self.surface = self.surface.shape(shape);
        self
    }
    /// Fallback color when no backdrop texture is supplied.
    pub fn fill(mut self, color: Color32) -> Self {
        self.surface = self.surface.fill(color);
        self
    }
    /// Up to three source-over or additive layers over a prepared backdrop.
    pub fn material(mut self, layers: impl IntoIterator<Item = crate::GlassColorLayer>) -> Self {
        self.surface = self.surface.material(layers);
        self
    }
    /// Override the toolbar's themed middle stroke. Pass `None` to omit it.
    pub fn edge_stroke(mut self, stroke: impl Into<Option<EdgeStroke>>) -> Self {
        self.theme_stroke = false;
        self.surface = self.surface.edge_stroke(stroke);
        self
    }
    /// Override the regular shadow or omit it with `None`.
    pub fn shadow_style(mut self, shadow: impl Into<Option<GlassShadow>>) -> Self {
        self.surface = self.surface.shadow_style(shadow);
        self
    }
    /// Fade the glass surface. With a flat fallback the content also fades.
    pub fn surface_alpha(mut self, alpha: f32) -> Self {
        self.surface = self.surface.surface_alpha(alpha);
        self
    }
    pub fn show<R>(self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let surface = if self.theme_stroke {
            self.surface
                .edge_stroke(EdgeStroke::middle(crate::Palette::of(ui).dark))
        } else {
            self.surface
        };
        Frame::NONE.inner_margin(self.padding).show(ui, |ui| {
            // Consume taps between actions without making the panel a tab stop.
            ui.scope_builder(UiBuilder::new().sense(Sense::CLICK), |ui| {
                surface.show(ui, content).inner
            })
            .inner
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};

    #[test]
    fn action_and_navigation_share_all_bloom_presets_and_shape_modes() {
        for dark in [false, true] {
            let ctx = Context::default();
            crate::Colors::fixed(dark).apply(&ctx);
            let draw = |actions: bool, squircle: bool, stroke: Option<EdgeStroke>| {
                let out = ctx.run(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(360., 120.))),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default()
                            .frame(Frame::NONE)
                            .show(ctx, |ui| {
                                let labels = ["", "", "", ""];
                                let texture = TextureId::User(3);
                                if actions {
                                    GlassActionBar::new(&labels)
                                        .backdrop_texture(texture)
                                        .squircle_enabled(squircle)
                                        .edge_stroke(stroke)
                                        .show(ui);
                                } else {
                                    let mut selected = 0;
                                    ui.add(
                                        GlassNavigationBar::new(&mut selected, &labels)
                                            .capsule_max_width(GlassNavigationBar::max_width(
                                                labels.len(),
                                            ))
                                            .backdrop_texture(texture)
                                            .squircle_enabled(squircle)
                                            .edge_stroke(stroke),
                                    );
                                }
                            });
                    },
                );
                out.shapes
                    .into_iter()
                    .find_map(|entry| match entry.shape {
                        Shape::Mesh(mesh) if mesh.texture_id == TextureId::default() => Some(mesh),
                        _ => None,
                    })
                    .expect("capsule rim and shadow")
            };
            for squircle in [false, true] {
                for stroke in [
                    None,
                    Some(EdgeStroke::small(dark)),
                    Some(EdgeStroke::middle(dark)),
                    Some(EdgeStroke::big(dark)),
                ] {
                    let action = draw(true, squircle, stroke);
                    let nav = draw(false, squircle, stroke);
                    assert!(std::sync::Arc::ptr_eq(&action, &nav));
                    assert_eq!(
                        action.vertices.iter().any(|v| v.color.r() > 0),
                        stroke.is_some()
                    );
                    assert!(action.vertices.iter().any(|v| v.color.a() > 0));
                }
            }
        }
    }

    #[test]
    fn action_shadow_and_rim_can_be_changed_independently() {
        let ctx = Context::default();
        let draw = |shadow: Option<GlassShadow>, stroke: Option<EdgeStroke>| {
            let out = ctx.run(RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    GlassActionBar::new(&["", ""])
                        .backdrop_texture(TextureId::User(3))
                        .shadow_style(shadow)
                        .edge_stroke(stroke)
                        .show(ui);
                });
            });
            assert!(out.shapes.iter().any(|entry| {
                matches!(&entry.shape, Shape::Mesh(mesh) if mesh.texture_id == TextureId::User(3))
            }));
            out.shapes.into_iter().find_map(|entry| match entry.shape {
                Shape::Mesh(mesh) if mesh.texture_id == TextureId::default() => Some(mesh),
                _ => None,
            })
        };
        let custom = GlassShadow {
            color: egui::Color32::RED,
            offset: vec2(6., 9.),
            ..GlassShadow::HIGH
        };
        let shadow = draw(Some(custom), None).expect("custom shadow");
        assert!(shadow.vertices.iter().any(|v| v.color == custom.color));
        assert!(draw(None, None).is_none());
        let rim = draw(None, Some(EdgeStroke::middle(false))).expect("rim without shadow");
        assert!(rim.vertices.iter().any(|v| v.color.g() > 0));
    }

    #[test]
    fn a_shrinking_navigation_group_only_blocks_its_visible_bounds() {
        let ctx = Context::default();
        let frame = |time, visible, events| {
            let mut clicked = false;
            let _ = ctx.run(
                RawInput {
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(Frame::NONE)
                        .show(ctx, |ui| {
                            let rect = Rect::from_min_size(Pos2::ZERO, vec2(300., 54.));
                            clicked = ui.interact(rect, Id::new("under"), Sense::CLICK).clicked();
                            glass_navigation_transition(
                                ui,
                                Id::new("bar"),
                                rect,
                                visible,
                                None,
                                None,
                                |bar| {
                                    let mut index = 0;
                                    bar.add(
                                        GlassNavigationBar::new(&mut index, &["A", "B"])
                                            .horizontal_margin(0.)
                                            .default_window_insets_padding(false),
                                    );
                                },
                            );
                        });
                },
            );
            clicked
        };
        frame(0., true, vec![]);
        frame(0.01, false, vec![]);
        frame(0.02, false, vec![]);
        // Freeze a mid-exit frame so the input and paint bounds coincide.
        frame(0.14, false, vec![]);
        for (x, exposed) in [(12., true), (150., false), (288., true)] {
            let pos = pos2(x, 27.);
            let pointer = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            frame(0.14, false, vec![Event::PointerMoved(pos), pointer(true)]);
            assert_eq!(frame(0.14, false, vec![pointer(false)]), exposed);
        }
    }

    #[test]
    fn switching_settled_bars_starts_on_the_composed_frame() {
        // Exercise the same public combination as GlassPage, including
        // a sizing retry and a refresh rate different from the probe.
        for hz in [60, 120] {
            let ctx = Context::default();
            let sample = |frame: u32, actions: bool| {
                let mut pair = None;
                let _ = ctx.run(
                    RawInput {
                        time: Some(f64::from(frame) / f64::from(hz)),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            let nav = Id::new("navigation");
                            let rect =
                                Rect::from_min_size(ui.next_widget_position(), vec2(300., 54.));
                            glass_navigation_transition(
                                ui,
                                nav,
                                rect,
                                !actions,
                                None,
                                None,
                                |row| {
                                    assert_eq!(row.is_enabled(), !actions);
                                },
                            );
                            let bar = ui.next_auto_id().with("glass_actions");
                            GlassActionBar::new(&["Share", "Move"])
                                .visible(actions)
                                .enter_delay_millis(100)
                                .show(ui);
                            pair = ui.data(|data| {
                                data.get_temp::<Motion>(nav.with("glass_navigation_transition"))
                                    .zip(data.get_temp::<Motion>(bar))
                            });
                        });
                        if frame == 2 && ctx.current_pass_index() == 0 {
                            ctx.request_discard("Repeat the visibility layout");
                        }
                    },
                );
                pair.unwrap()
            };
            assert_eq!(sample(0, false).0.opacity, 1.);
            assert_eq!(sample(1, true).0.opacity, 1.);
            assert_eq!(sample(2, true).0.opacity, 1.);
            sample(3, true);
            let closing = sample(4, true).0;
            let t = (2000 / hz) as f32 * 0.001;
            let x = std::f32::consts::TAU / 0.3 * t;
            assert!((closing.opacity - (1. + x) * (-x).exp()).abs() < 1e-5);
            let deadline = 1 + hz / 10;
            for tick in 5..=deadline + 1 {
                assert_eq!(sample(tick, true).1.opacity, 0.);
            }
            let entering = sample(deadline + 5, true).1;
            let fade = 4. / hz as f32 / 0.15;
            assert!((entering.opacity - fade).abs() < 1e-5);
            let exit = 2 * hz;
            for tick in exit..=exit + 2 {
                assert_eq!(sample(tick, false).1.opacity, 1.);
            }
            let leaving = sample(exit + 6, false).1;
            assert!((leaving.opacity - (1. - fade)).abs() < 1e-5);
            ctx.style_mut(|style| style.animation_time = 0.);
            let (nav, bar) = sample(exit + 7, false);
            assert_eq!((nav.opacity, bar.opacity), (1., 0.));
        }
    }

    #[test]
    fn action_fade_includes_offset_shadow_outside_the_hit_rect() {
        let ctx = Context::default();
        let mut response = Rect::NOTHING;
        for time in [0., 0.175] {
            let _ = ctx.run(
                RawInput {
                    time: Some(time),
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 140.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(Frame::NONE)
                        .show(ctx, |ui| {
                            response = GlassActionBar::new(&["Share", "Move"])
                                .enter_delay_millis(100)
                                .shadow_style(GlassShadow::EXTRA_HIGH)
                                .foreground_filter(|ui, _, bounds, _| {
                                    ui.data_mut(|d| {
                                        d.insert_temp(Id::new("action_bounds"), bounds)
                                    });
                                })
                                .show(ui)
                                .response
                                .rect;
                        });
                },
            );
        }
        let bounds = ctx
            .data(|d| d.get_temp::<Rect>(Id::new("action_bounds")))
            .unwrap();
        let shadow = GlassShadow::EXTRA_HIGH;
        assert_eq!(response.size(), vec2(400., 75.));
        let capsule = Rect::from_min_size(response.min + vec2(110., 0.), vec2(180., 54.));
        assert_eq!(
            bounds,
            capsule
                .translate(shadow.offset / 3.)
                .expand(shadow.radius / 3.)
        );
    }

    #[test]
    fn delayed_entry_keeps_the_spring_and_linear_fade_independent() {
        let ctx = Context::default();
        let sample = |time, visible| {
            let mut result = None;
            let _ = ctx.run(
                RawInput {
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        result = Some(Motion::sample(
                            ui,
                            Id::new("actions"),
                            Bar::Actions,
                            visible,
                            0.1,
                        ));
                    });
                },
            );
            result.unwrap()
        };
        assert_eq!(sample(0., true).opacity, 0.);
        assert_eq!(sample(0.09, true).position, 0.);
        let entering = sample(0.175, true);
        assert!((entering.opacity - 0.5).abs() < 1e-5);
        assert!(entering.position > 0. && entering.position < 1.);
        let exit = sample(0.175, false);
        assert_eq!(exit.position, entering.position);
        assert_eq!(exit.velocity, entering.velocity);
        let halfway = sample(0.25, false);
        assert!((halfway.opacity - 0.25).abs() < 1e-5);
        let reversed = sample(0.25, true);
        assert_eq!(reversed.start, 0.25);
        assert_eq!(reversed.position, halfway.position);
        assert_eq!(reversed.velocity, halfway.velocity);
        assert_eq!(sample(1., true).position, 1.);
    }

    #[test]
    fn empty_actions_drop_the_previous_transition_and_restart_delayed_entry() {
        let ctx = Context::default();
        let draw = |time, count| {
            let mut height = 0.;
            let _ = ctx.run(
                RawInput {
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let labels = ["Share", "Move"];
                        let result = GlassActionBar::new(&labels[..count])
                            .enter_delay_millis(100)
                            .show(ui);
                        height = result.response.rect.height();
                        assert!(result.inner.is_none());
                    });
                },
            );
            height
        };
        assert_eq!(draw(0., 2), 0.);
        assert!(draw(1., 2) > 0.);
        assert_eq!(draw(2., 0), 0.);
        assert_eq!(draw(3., 1), 0.);
        assert_eq!(draw(3.090, 1), 0.);
        assert!(draw(3.175, 1) > 0.);
        assert_eq!(draw(4., 0), 0.);
        assert_eq!(draw(5., 2), 0.);
    }

    #[test]
    fn actions_reject_clipped_down_and_do_not_replay_a_cancelled_press() {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let mut calls = Vec::new();
        let mut draw = |enabled: bool, events| {
            let mut fired = None;
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(320., 120.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(Frame::NONE)
                        .show(ctx, |ui| {
                            ui.add_enabled_ui(enabled, |ui| {
                                let result = GlassActionBar::new(&["Share", "Move"])
                                    .horizontal_margin(0.)
                                    .default_window_insets_padding(false)
                                    .on_action(|i| calls.push(i))
                                    .show(ui);
                                fired = result.inner;
                            });
                        });
                },
            );
            fired
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let center = pos2(119., 27.);
        // The 180-point capsule starts at x=70, its clickable row at x=78.
        // The first pixel row is still clipped by the surrounding glass.
        let corner = pos2(79., 1.);
        draw(true, vec![]);
        assert_eq!(
            draw(true, vec![button(corner, true), button(corner, false)]),
            None
        );
        draw(true, vec![button(corner, true)]);
        assert_eq!(draw(true, vec![button(corner, false)]), None);
        draw(true, vec![button(center, true)]);
        draw(false, vec![]);
        draw(true, vec![]);
        assert_eq!(draw(true, vec![button(center, false)]), None);
        draw(true, vec![button(center, true)]);
        assert_eq!(
            draw(
                true,
                vec![
                    Event::WindowFocused(false),
                    Event::WindowFocused(true),
                    button(center, false)
                ]
            ),
            None
        );
        draw(true, vec![button(center, true)]);
        assert_eq!(draw(true, vec![button(center, false)]), Some(0));
        assert_eq!(calls, [0]);
    }

    #[test]
    fn visibility_changes_cancel_a_press_even_without_a_move() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let draw = |visible, pressed: Option<bool>| {
            let pos = pos2(159., 24.);
            let mut events = vec![Event::PointerMoved(pos)];
            if let Some(pressed) = pressed {
                events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                });
            }
            let mut result = None;
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 160.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(Frame::NONE)
                        .show(ctx, |ui| {
                            let before = ui.next_widget_position();
                            let bar = GlassActionBar::new(&["Share", "Move"])
                                .visible(visible)
                                .show(ui);
                            if !visible {
                                assert_eq!(before, ui.next_widget_position());
                            }
                            result = bar.inner;
                        });
                },
            );
            result
        };
        draw(true, None);
        draw(true, Some(true));
        draw(false, None);
        draw(true, None);
        assert_eq!(draw(true, Some(false)), None);
        draw(true, Some(true));
        assert_eq!(draw(true, Some(false)), Some(0));
    }

    #[test]
    fn icon_actions_share_the_badge_anchor_and_expose_a_button_name() {
        use egui::output::OutputEvent;

        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let pos = pos2(241., 65.);
        let pointer = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let fill = Color32::from_rgba_unmultiplied(23, 157, 31, 177);
        let draw = |events| {
            let icons = std::cell::RefCell::new([(Rect::NOTHING, Color32::TRANSPARENT); 2]);
            let mut fired = None;
            let out = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 160.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(Frame::NONE)
                        .show(ctx, |ui| {
                            let result = GlassActionBar::new(&["", ""])
                                .default_window_insets_padding(false)
                                .icon_painter(|_, i, rect, color| {
                                    icons.borrow_mut()[i] = (rect, color)
                                })
                                .content_description(1, "Share image")
                                .content_description(usize::MAX, "Ignored")
                                .badge(0, Badge::new("8").container_color(Color32::RED))
                                .badge(usize::MAX, Badge::dot())
                                .min_height(72.)
                                .content_color(Color32::BLUE)
                                .indicator_color(fill)
                                .show(ui);
                            assert_eq!(result.response.rect.height(), 72.);
                            assert!(!result.response.changed());
                            fired = result.inner;
                        });
                },
            );
            (out, icons.into_inner(), fired)
        };
        let (idle, icons, _) = draw(vec![]);
        assert_eq!(icons.map(|(_, color)| color), [Color32::BLUE; 2]);
        let badge = idle
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                Shape::Path(p) if p.fill == Color32::RED => Some(Rect::from_points(&p.points)),
                _ => None,
            })
            .expect("badge on the first icon");
        assert!(badge.min.distance(icons[0].0.right_top() - vec2(12., 2.)) < 0.001);
        assert!(!idle.shapes.iter().any(|shape| matches!(&shape.shape,
            Shape::Text(t) if t.galley.text() == "Share image"
        )));
        let (down, pressed, _) = draw(vec![Event::PointerMoved(pos), pointer(true)]);
        assert_eq!(pressed[0], icons[0]);
        assert_eq!(pressed[1], (icons[1].0, Color32::BLUE.gamma_multiply(0.6)));
        assert!(down.shapes.iter().any(|shape| matches!(&shape.shape,
            Shape::Path(p) if p.fill == fill && Rect::from_points(&p.points).contains(pos)
        )));
        let (released, restored, fired) = draw(vec![pointer(false)]);
        assert_eq!(restored, icons);
        assert_eq!(fired, Some(1));
        assert!(
            released
                .platform_output
                .events
                .iter()
                .any(|event| matches!(event,
                    OutputEvent::Clicked(info) if info.typ == egui::WidgetType::Button
                        && info.selected.is_none() && info.label.as_deref() == Some("Share image")
                ))
        );
    }

    #[test]
    fn exiting_actions_leave_outer_margins_and_the_safe_bottom_clickable() {
        let ctx = Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(400., 120.));
        let draw = |visible, events| {
            let mut clicked = false;
            let _ = ctx.run(
                RawInput {
                    time: Some(if visible { 0. } else { 0.01 }),
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(Frame::NONE)
                        .show(ctx, |ui| {
                            clicked = ui
                                .interact(screen, Id::new("behind actions"), Sense::CLICK)
                                .clicked();
                            let bar = GlassActionBar::new(&["Share", "Move"])
                                .visible(visible)
                                .show(ui);
                            assert_eq!(bar.response.rect.size(), vec2(400., 75.));
                            assert_eq!(bar.inner, None);
                        });
                },
            );
            clicked
        };
        draw(true, vec![]);
        draw(false, vec![]);
        // Hold the first exit frame still. Only x=110..290, y=0..54 is occupied.
        for (pos, exposed) in [
            (pos2(50., 27.), true),
            (pos2(159., 27.), false),
            (pos2(350., 27.), true),
            (pos2(200., 66.), true),
        ] {
            let button = |pressed| Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: Modifiers::NONE,
            };
            draw(false, vec![Event::PointerMoved(pos), button(true)]);
            assert_eq!(draw(false, vec![button(false)]), exposed);
        }
    }

    #[test]
    fn action_capsule_bounds_and_hit_targets_follow_the_item_count_in_both_directions() {
        for rtl in [false, true] {
            for (width, count, start, size) in [
                (140., 2, 0., 140.),
                (401., 1, 152., 98.),
                (401., 2, 111., 180.),
                (401., 3, 70., 262.),
                (401., 5, 29., 344.),
            ] {
                let ctx = Context::default();
                let _ = ctx.run(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 120.))),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default()
                            .frame(Frame::NONE)
                            .show(ctx, |ui| {
                                let align = if rtl {
                                    egui::Align::Max
                                } else {
                                    egui::Align::Min
                                };
                                ui.with_layout(egui::Layout::top_down(align), |ui| {
                                    let labels = [""; 5];
                                    let row =
                                        GlassActionBar::new(&labels[..count]).show(ui).response;
                                    assert_eq!(row.rect.size(), vec2(width, 75.));
                                    let id = row.id.with(("glass", count, true, rtl));
                                    let cell =
                                        |i: usize| ctx.read_response(id.with(i)).unwrap().rect;
                                    let a = cell(0);
                                    let b = cell(count - 1);
                                    let group = a.union(b);
                                    assert!((group.left() - start - 8.).abs() < 0.001);
                                    assert!((group.right() - (start + size - 8.)).abs() < 0.001);
                                    if count > 1 {
                                        assert_eq!(a.left() > b.left(), rtl);
                                    }
                                });
                            });
                    },
                );
            }
        }
    }

    #[test]
    fn action_press_rounds_each_inset_without_widening_the_button() {
        let ctx = crate::typography::test_metrics_context(true);
        ctx.style_mut(|style| style.animation_time = 0.);
        let density = 1.75;
        let draw = |events| {
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(344., 120.))),
                events,
                ..Default::default()
            };
            input
                .viewports
                .entry(input.viewport_id)
                .or_default()
                .native_pixels_per_point = Some(density);
            let mut button = Rect::NOTHING;
            let out = ctx.run(input, |ctx| {
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| {
                        let result = GlassActionBar::new(&["", "", "", ""])
                            .horizontal_margin(0.)
                            .default_window_insets_padding(false)
                            .indicator_color(Color32::GREEN)
                            .show(ui);
                        let id = result.response.id.with(("glass", 4usize, true, false));
                        button = ctx.read_response(id.with(1usize)).unwrap().rect;
                    });
            });
            (button, out)
        };
        let (button, _) = draw(vec![]);
        let pos = button.center();
        let (pressed, out) = draw(vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ]);
        assert_eq!(pressed, button);
        let fill = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Path(p) if p.fill == Color32::GREEN => Some(Rect::from_points(&p.points)),
                _ => None,
            })
            .expect("pressed action");
        // 5dp overhang and 3dp inset round to 9px and 5px on each edge.
        let padding = vec2(9., -5.);
        assert!(((button.min - fill.min) * density - padding).length() < 0.001);
        assert!(((fill.max - button.max) * density - padding).length() < 0.001);
    }

    #[test]
    fn independent_keyboard_actions_fire_once_each_across_a_discarded_pass() {
        use egui::Key;

        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut callbacks = Vec::new();
        let mut draw = |events, repeat: bool| {
            let mut results = Vec::new();
            let mut centers = [Pos2::ZERO; 2];
            let output = ctx.run(
                RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 160.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let result = GlassActionBar::new(&["Share", "Move"])
                            .icons(&[Symbol::Share, Symbol::More])
                            .indicator_color(Color32::GREEN)
                            .on_action(|i| callbacks.push(i))
                            .show(ui);
                        results.push(result.inner);
                        let id = result.response.id.with(("glass", 2usize, true, false));
                        centers = [0usize, 1]
                            .map(|i| ctx.read_response(id.with(i)).unwrap().rect.center());
                        if !repeat {
                            ui.memory_mut(|m| m.request_focus(id.with(1usize)));
                        }
                    });
                    if repeat && ctx.current_pass_index() == 0 {
                        ctx.request_discard("Repeat action layout");
                    }
                },
            );
            // The panel can clip a rounded end action into a mesh. Check
            // the visible fill and which button it covers after tessellation.
            let mut highlight = Rect::NOTHING;
            for job in ctx.tessellate(output.shapes, output.pixels_per_point) {
                let egui::epaint::Primitive::Mesh(mesh) = job.primitive else {
                    continue;
                };
                for vertex in mesh.vertices {
                    if vertex.color == Color32::GREEN && job.clip_rect.contains(vertex.pos) {
                        highlight.extend_with(vertex.pos);
                    }
                }
            }
            let highlighted = highlight.is_positive();
            assert_eq!(centers.map(|p| highlight.contains(p)), [false, highlighted]);
            (results, highlighted)
        };
        let keys = |pressed| {
            [Key::Space, Key::Enter]
                .map(|key| Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
                .to_vec()
        };
        assert_eq!(draw(vec![], false), (vec![None], false));
        assert_eq!(draw(keys(true), false), (vec![None], true));
        assert_eq!(draw(keys(false), true), (vec![Some(1), None], false));
        assert_eq!(callbacks, [1, 1]);
    }

    #[test]
    fn repeated_activation_and_canceled_drag_do_not_select_a_tab() {
        let ctx = Context::default();
        let mut callbacks = Vec::new();
        let mut run = |events: Vec<Event>, enabled| {
            let mut fired = None;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 160.))),
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| {
                        ui.add_enabled_ui(enabled, |ui| {
                            let bar = GlassActionBar::new(&["Share", "Move"])
                                .on_action(|i| callbacks.push(i))
                                .show(ui);
                            assert!(!bar.response.changed());
                            fired = bar.inner;
                        });
                    });
            });
            fired
        };
        let click = |x, pressed| Event::PointerButton {
            pos: pos2(x, 25.),
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        run(vec![], true);
        for _ in 0..2 {
            assert_eq!(run(vec![click(159., true)], true), None);
            assert_eq!(run(vec![click(159., false)], true), Some(0));
        }
        run(vec![click(159., true)], true);
        run(vec![Event::PointerMoved(pos2(241., 25.))], true);
        assert_eq!(run(vec![click(241., false)], true), None);
        run(vec![click(241., true)], false);
        assert_eq!(run(vec![click(241., false)], false), None);
        assert_eq!(callbacks, [0, 0]);
    }

    #[test]
    fn transformed_navigation_and_retained_action_sample_their_screen_positions() {
        let ctx = Context::default();
        let screen = Rect::from_min_size(pos2(3., 7.), vec2(500., 190.));
        let panel = Rect::from_min_size(pos2(28., 28.), vec2(300., 54.));
        let bar = TextureId::User(71);
        let button = TextureId::User(72);
        let shape = crate::GlassShape::corners(21., 0., 5., 13.);
        // Move only the parent first, then shrink and reverse the action.
        for (time, x, visible) in [
            (0., 0., true),
            (0.01, 32., true),
            (0.02, 32., false),
            (0.06, 32., false),
            (0.06, 32., true),
        ] {
            let out = ctx.run(
                RawInput {
                    screen_rect: Some(screen),
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(Frame::NONE)
                        .show(ctx, |ui| {
                            ctx.set_transform_layer(
                                ui.layer_id(),
                                TSTransform::new(vec2(x, 7.), 1.125),
                            );
                            GlassNavigationLayout::new("moving", Vec2::splat(54.))
                                .backdrop_texture(button)
                                .show_at(
                                    ui,
                                    panel,
                                    visible,
                                    |ui| {
                                        let mut index = 0;
                                        ui.add(
                                            GlassNavigationBar::new(&mut index, &["A", "B"])
                                                .shape(shape)
                                                .backdrop_texture(bar)
                                                .horizontal_margin(0.)
                                                .default_window_insets_padding(false),
                                        );
                                    },
                                    |ui| {
                                        ui.add(
                                            crate::GlassIconButton::new(Symbol::Search, "Search")
                                                .size(54.)
                                                .shape(shape)
                                                .backdrop_texture(button),
                                        );
                                    },
                                );
                        });
                },
            );
            let jobs = ctx.tessellate(out.shapes, out.pixels_per_point);
            for texture in [bar, button] {
                let mesh = jobs
                    .iter()
                    .find_map(|job| match &job.primitive {
                        egui::epaint::Primitive::Mesh(mesh) if mesh.texture_id == texture => {
                            Some(mesh)
                        }
                        _ => None,
                    })
                    .expect("visible glass");
                for vertex in &mesh.vertices {
                    let pixel = screen.min + vertex.uv.to_vec2() * screen.size();
                    assert!(pixel.distance(vertex.pos) < 0.001, "{time} {texture:?}");
                }
            }
        }
    }

    #[test]
    fn only_a_flat_action_bar_fades_its_buttons_with_the_surface() {
        use std::cell::Cell;

        let texture = TextureId::User(82);
        for alpha in [0., 0.5] {
            for (prepared, renderer, expected) in [
                (false, None, alpha),
                (true, None, 1.),
                (false, Some(false), alpha * 0.5),
                (true, Some(false), 1.),
                (false, Some(true), 1.),
            ] {
                let seen = Cell::new(None);
                let _ = Context::default().run(Default::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.set_opacity(0.5);
                        let mut bar = GlassActionBar::new(&[""])
                            .surface_alpha(alpha)
                            .icon_painter(|p, _, _, _| seen.set(Some(p.opacity())));
                        if prepared {
                            bar = bar.backdrop_texture(texture);
                        }
                        if renderer.is_some() {
                            let effect = crate::GlassEffect::new().alpha(0.5).styled_material_with(
                                None,
                                |_, request| {
                                    assert_eq!(request.request.alpha, alpha * 0.5);
                                    (renderer == Some(true)).then_some(texture)
                                },
                            );
                            bar = bar.effect(effect);
                        }
                        let _ = bar.show(ui);
                        assert_eq!(ui.opacity(), 0.5);
                    });
                });
                assert_eq!(
                    seen.get(),
                    Some(expected * 0.5),
                    "{alpha} {prepared} {renderer:?}"
                );
            }
        }
    }

    #[test]
    fn toolbar_flat_fill_bypasses_blends_and_fades_the_content() {
        use crate::GlassColorLayer::{PlusLighter, SrcOver};
        let texture = TextureId::User(83);
        for prepared in [false, true] {
            let out = Context::default().run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let mut toolbar = GlassFloatingToolbar::new()
                        .edge_stroke(None)
                        .shadow_style(None)
                        .fill(Color32::GREEN)
                        .material([SrcOver(Color32::RED), PlusLighter(Color32::BLUE)])
                        .surface_alpha(0.5);
                    if prepared {
                        toolbar = toolbar.backdrop_texture(texture);
                    }
                    toolbar.show(ui, |ui| {
                        assert_eq!(ui.opacity(), if prepared { 1. } else { 0.5 });
                        let _ = ui.allocate_exact_size(vec2(88., 44.), Sense::hover());
                    });
                });
            });
            assert!(out.shapes.iter().any(|entry| {
                let Shape::Vec(parts) = &entry.shape else { return false };
                if prepared {
                    matches!(parts.as_slice(), [Shape::Mesh(base), Shape::Path(over), Shape::Path(plus)]
                        if base.texture_id == texture
                            && over.fill == Color32::RED.gamma_multiply(0.5)
                            && plus.fill == Color32::BLUE.additive().gamma_multiply(0.5))
                } else {
                    matches!(parts.as_slice(), [Shape::Path(fill)]
                        if fill.fill == Color32::GREEN.gamma_multiply(0.5))
                }
            }));
        }
    }

    #[test]
    fn toolbar_background_blocks_taps_but_not_child_buttons_or_the_outer_margin() {
        let ctx = Context::default();
        let frame = |events| {
            let mut result = None;
            let input = RawInput {
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let behind = ui.interact(ui.max_rect(), ui.id().with("behind"), Sense::CLICK);
                    let bar = GlassFloatingToolbar::new().show(ui, |ui| {
                        Frame::NONE.inner_margin(16).show(ui, |ui| {
                            ui.add(crate::IconButton::symbol(Symbol::Edit, "Edit"))
                        })
                    });
                    let surface = bar.inner.response.rect;
                    let button = bar.inner.inner;
                    let at = |left, right| pos2((left + right) * 0.5, button.rect.center().y);
                    let margin = at(bar.response.rect.left(), surface.left());
                    let background = at(surface.left(), button.rect.left());
                    result = Some((
                        [margin, background, button.rect.center()],
                        (behind.clicked(), button.clicked()),
                    ));
                });
            });
            result.unwrap()
        };
        let [margin, background, button] = frame(vec![]).0;
        let tap = |pos| {
            let pointer = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            frame(vec![Event::PointerMoved(pos), pointer(true)]);
            frame(vec![pointer(false)]).1
        };
        assert_eq!(tap(margin), (true, false));
        assert_eq!(tap(background), (false, false));
        assert_eq!(tap(button), (false, true));
    }

    #[test]
    fn toolbar_keeps_themed_and_custom_edges_separate_from_the_face() {
        let ctx = Context::default();
        let shape = crate::GlassShape::corners(2., 14., 8., 0.);
        let rect = Rect::from_min_size(pos2(12., 8.), vec2(88., 44.));
        let path = shape.contour(rect, false);
        let draw = |configure: fn(GlassFloatingToolbar) -> GlassFloatingToolbar| {
            ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| {
                        configure(
                            GlassFloatingToolbar::new()
                                .shape(shape)
                                .fill(Color32::GREEN),
                        )
                        .show(ui, |ui| ui.allocate_exact_size(rect.size(), Sense::hover()));
                    });
            })
            .shapes
        };
        let flat = draw(|bar| bar.edge_stroke(None).shadow_style(None));
        assert!(flat.iter().any(|entry| matches!(&entry.shape, Shape::Vec(parts)
            if matches!(parts.as_slice(), [Shape::Path(body)] if body.fill == Color32::GREEN && body.points == path))));
        assert!(
            !flat
                .iter()
                .any(|entry| matches!(&entry.shape, Shape::Mesh(_)))
        );
        for dark in [false, true] {
            crate::Colors::fixed(dark).apply(&ctx);
            let themed = draw(|bar| bar.shadow_style(None));
            let edge = crate::glass_effect::lighting(
                &path,
                rect,
                1.,
                1.,
                Some(EdgeStroke::middle(dark)),
                None,
            );
            assert!(themed.iter().any(
                |entry| matches!(&entry.shape, Shape::Mesh(mesh) if mesh.vertices == edge.vertices)
            ));
        }
        let glass = draw(|bar| {
            bar.backdrop_texture(TextureId::User(81))
                .material([crate::GlassColorLayer::SrcOver(Color32::BLUE)])
                .shadow_style(GlassShadow::HIGH)
                .edge_stroke(EdgeStroke::big(false))
        });
        assert!(glass.iter().any(|entry| matches!(&entry.shape, Shape::Vec(parts)
            if matches!(parts.as_slice(), [Shape::Mesh(shadow), Shape::Mesh(face), Shape::Path(layer)]
                if shadow.texture_id == TextureId::default() && face.texture_id == TextureId::User(81) && layer.fill == Color32::BLUE))));
        let edge =
            crate::glass_effect::lighting(&path, rect, 1., 1., Some(EdgeStroke::big(false)), None);
        assert!(glass.iter().any(
            |entry| matches!(&entry.shape, Shape::Mesh(mesh) if mesh.vertices == edge.vertices)
        ));
    }

    #[test]
    fn toolbar_wraps_content_and_keeps_its_padding_outside() {
        let ctx = Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default()
                .frame(Frame::NONE)
                .show(ctx, |ui| {
                    let panel = GlassFloatingToolbar::new().show(ui, |ui| {
                        ui.allocate_exact_size(vec2(88., 44.), Sense::click()).0
                    });
                    assert_eq!(panel.inner.min, pos2(12., 8.));
                    assert_eq!(panel.response.rect.size(), vec2(112., 60.));
                });
        });
    }
}
