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

use crate::{EdgeStroke, GlassNavigationBar, GlassSurface, Symbol, glass::BarStroke};
use egui::{
    Frame, Id, InnerResponse, Margin, Rect, Sense, Shape, TextureId, Ui, UiBuilder, Vec2,
    emath::TSTransform, layers::ShapeIdx, vec2,
};

/// Host hook for rendering a fading bar as an isolated foreground layer.
/// Arguments are the parent UI, a reserved shape before the group's draws,
/// the visible bounds, and opacity. Use a blur radius of 18 × (1 − opacity).
pub type GlassBarFilter = fn(&Ui, ShapeIdx, Rect, f32);

#[derive(Clone, Copy, PartialEq)]
enum Bar {
    Navigation,
    Actions,
}

#[derive(Clone, Copy)]
struct Motion {
    visible: bool,
    session: u64,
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
            start: now,
            previous: now,
            position: value,
            velocity: 0.,
            from: value,
            opacity: value,
        }
    }

    fn advance(&mut self, now: f64, bar: Bar) {
        let dt = (now - self.previous.max(self.start)).max(0.) as f32;
        self.previous = now;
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
        let (s, c) = if bar == Bar::Navigation {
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
            Bar::Navigation => self.position.clamp(0., 1.),
        };
    }

    fn sample(ui: &Ui, id: Id, bar: Bar, visible: bool, delay: f64) -> Self {
        let now = ui.input(|i| i.time);
        let animate = ui.style().animation_time > 0.;
        let state = ui.data_mut(|data| {
            let state =
                data.get_temp_mut_or_insert_with(id, || Self::new(visible && delay == 0., now));
            state.advance(now, bar);
            if state.visible != visible {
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
        } else if state.position != f32::from(visible)
            || state.opacity != f32::from(visible)
            || state.velocity != 0.
        {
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
    let state = Motion::sample(ui, key, Bar::Navigation, visible, delay);
    if state.opacity <= 0. {
        ui.skip_ahead_auto_ids(1);
        return;
    }
    if !visible {
        ui.interact(rect, key.with("exit"), Sense::CLICK | Sense::DRAG);
    }
    NavigationLayer {
        rect,
        texture,
        filter,
        scale: 0.6 + 0.4 * state.opacity,
    }
    .paint(ui, key, state, content);
}

struct NavigationLayer {
    rect: Rect,
    texture: Option<TextureId>,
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
        let screen = ctx.screen_rect();
        ctx.graphics_mut(|g| {
            let mut painted = std::mem::take(g.entry(layer));
            painted.transform(local);
            let target = g.entry(parent);
            for n in 0..painted.next_idx().0 {
                painted.mutate_shape(ShapeIdx(n), |clipped| {
                    let mut shape = std::mem::replace(&mut clipped.shape, Shape::Noop);
                    if let Some(texture) = texture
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
    labels: &'a [&'a str],
    icons: &'a [Symbol],
    texture: Option<TextureId>,
    padding: bool,
    alpha: f32,
    scale: f32,
    margin: f32,
    visible: bool,
    delay: u64,
    stroke: BarStroke,
    squircle: bool,
    filter: Option<GlassBarFilter>,
}

impl<'a> GlassActionBar<'a> {
    pub fn new(labels: &'a [&'a str]) -> Self {
        Self {
            labels,
            icons: &[],
            texture: None,
            padding: true,
            alpha: 1.,
            scale: 1.,
            margin: 24.,
            visible: true,
            delay: 0,
            stroke: BarStroke::Width(0.8),
            squircle: true,
            filter: None,
        }
    }

    pub fn icons(mut self, icons: &'a [Symbol]) -> Self {
        self.icons = icons;
        self
    }
    pub fn backdrop_texture(mut self, texture: TextureId) -> Self {
        self.texture = Some(texture);
        self
    }
    pub fn default_window_insets_padding(mut self, enabled: bool) -> Self {
        self.padding = enabled;
        self
    }
    pub fn horizontal_margin(mut self, points: f32) -> Self {
        self.margin = points;
        self
    }
    pub fn surface_alpha(mut self, alpha: f32) -> Self {
        self.alpha = alpha;
        self
    }
    pub fn font_scale(mut self, scale: f32) -> Self {
        self.scale = scale;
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
        self.stroke.set_width(width);
        self
    }
    /// Replace the capsule's bloom stroke. Pass `None` to keep only its shadow.
    pub fn edge_stroke(mut self, stroke: impl Into<Option<EdgeStroke>>) -> Self {
        self.stroke = BarStroke::Custom(stroke.into());
        self
    }
    /// Follow the same capsule and press shape setting as the navigation bar.
    pub fn squircle_enabled(mut self, enabled: bool) -> Self {
        self.squircle = enabled;
        self
    }
    pub fn foreground_filter(mut self, filter: GlassBarFilter) -> Self {
        self.filter = Some(filter);
        self
    }

    /// Returns the index that was activated during this frame.
    pub fn show(self, ui: &mut Ui) -> InnerResponse<Option<usize>> {
        let key = ui.next_auto_id().with("glass_actions");
        let state = Motion::sample(
            ui,
            key,
            Bar::Actions,
            self.visible,
            self.delay as f64 / 1000.,
        );
        if state.opacity <= 0. || self.labels.is_empty() {
            ui.skip_ahead_auto_ids(2);
            return InnerResponse {
                inner: None,
                response: ui.interact(
                    Rect::from_min_size(ui.next_widget_position(), Vec2::ZERO),
                    key,
                    Sense::hover(),
                ),
            };
        }
        let offset = vec2(0., 15. * (1. - state.position));
        let rect = ui.available_rect_before_wrap().translate(offset);
        let (mut child, slot) = state.child(ui, key, rect, self.filter, ui.layer_id());
        let mut placeholder = 0;
        let mut bar = GlassNavigationBar::new(&mut placeholder, self.labels)
            .default_window_insets_padding(self.padding)
            .squircle_enabled(self.squircle)
            .surface_alpha(self.alpha)
            .font_scale(self.scale)
            .horizontal_margin(self.margin);
        bar.stroke = self.stroke;
        if let Some(texture) = self.texture {
            bar = bar.backdrop_texture(texture);
        }
        if !self.icons.is_empty() {
            bar = bar.icon_painter(|p, i, rect, color, _| {
                if let Some(icon) = self.icons.get(i) {
                    icon.paint(p, rect, color);
                }
            });
        }
        let mut inner = None;
        let response = bar.render(&mut child, Some(&mut inner));
        if !self.visible {
            ui.interact(response.rect, key.with("exit"), Sense::CLICK | Sense::DRAG);
        }
        ui.advance_cursor_after_rect(response.rect.translate(-offset));
        if let (Some(filter), Some(slot)) = (self.filter, slot) {
            filter(ui, slot, response.rect, state.opacity);
        }
        InnerResponse { inner, response }
    }
}

/// A content-sized panel whose outer padding lies outside the glass.
pub struct GlassFloatingToolbar {
    surface: GlassSurface,
    padding: Margin,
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
    pub fn surface_alpha(mut self, alpha: f32) -> Self {
        self.surface = self.surface.surface_alpha(alpha);
        self
    }
    pub fn show<R>(self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        Frame::NONE.inner_margin(self.padding).show(ui, |ui| {
            // Consume taps between actions without making the panel a tab stop.
            ui.scope_builder(UiBuilder::new().sense(Sense::CLICK), |ui| {
                self.surface.show(ui, content).inner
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
    fn visibility_changes_cancel_a_press_even_without_a_move() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let draw = |visible, pressed: Option<bool>| {
            let pos = pos2(100., 24.);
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
    fn repeated_activation_and_canceled_drag_do_not_select_a_tab() {
        let ctx = Context::default();
        let run = |events: Vec<Event>, enabled| {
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
                            let bar = GlassActionBar::new(&["Share", "Move"]).show(ui);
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
            assert_eq!(run(vec![click(100., true)], true), None);
            assert_eq!(run(vec![click(100., false)], true), Some(0));
        }
        run(vec![click(100., true)], true);
        run(vec![Event::PointerMoved(pos2(280., 25.))], true);
        assert_eq!(run(vec![click(280., false)], true), None);
        run(vec![click(280., true)], false);
        assert_eq!(run(vec![click(280., false)], false), None);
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
