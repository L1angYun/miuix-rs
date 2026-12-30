// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from MiuixPopupUtils.kt (Apache-2.0).

use super::{Host, RecordedRows, fade, replay_rows, store_popup_with_input};
use crate::{
    Colors, SinOutEasing, Squircle,
    glass_popup::{clear_transform, release_targets},
};
use egui::{Id, LayerId, Popup, Ui, UiBuilder, Vec2, emath::TSTransform, vec2};
use std::{hash::Hash, time::Duration};

/// Custom foreground content without a menu surface or automatic outside dismissal.
/// Submit once per frame under a stable id, including during exit. Back and
/// `ui.close()` from interactive content set the visibility flag to false.
/// A reopen waits for both fades to finish. Only the retained drawing is
/// shown while closing.
///
/// ```
/// use miuix::{PopupLayout, egui};
/// use std::time::Duration;
/// fn notice(ui: &mut egui::Ui, visible: &mut bool) {
///     let _ = PopupLayout::new("notice")
///         .render_in_root_scaffold(false)
///         .enable_touch_blocking(false)
///         .content_fade(Duration::ZERO, Duration::from_millis(150))
///         .dim_fade(Duration::from_millis(300), Duration::from_millis(80))
///         .show(ui, visible, |ui| {
///             if ui.button("Done").clicked() { ui.close(); }
///         });
/// }
/// ```
#[must_use = "Call show every frame"]
pub struct PopupLayout {
    id: Id,
    root: bool,
    block: bool,
    interactive: bool,
    back: bool,
    dim: bool,
    content: [Duration; 2],
    backdrop: Option<[Duration; 2]>,
}

#[derive(Default, Clone)]
struct State {
    since: f64,
    leaving: bool,
    from: Vec2,
    rows: Option<RecordedRows>,
}

impl PopupLayout {
    /// The id must be unique within the viewport.
    pub fn new(id: impl Hash) -> Self {
        Self {
            id: Id::new(("miuix.custom.popup", id)),
            root: true,
            block: true,
            interactive: true,
            back: true,
            dim: true,
            content: [200, 150].map(Duration::from_millis),
            backdrop: None,
        }
    }

    /// Use the nearest scaffold and clip both input and output to it when false.
    pub fn render_in_root_scaffold(mut self, root: bool) -> Self {
        self.root = root;
        self
    }

    /// Block taps behind the content, independently of the dim color.
    /// Set false during exit to pass through while the backdrop fades.
    pub fn enable_touch_blocking(mut self, enabled: bool) -> Self {
        self.block = enabled;
        self
    }

    /// Keep visible content drawing under another panel without receiving
    /// input. Defaults to true. When false, the closure still runs with the
    /// same widget ids in a disabled UI. Its `ui.close()` is ignored. Keep
    /// application mutations and separate windows outside the disabled UI.
    ///
    /// Back handling and the backdrop are independent. Disable
    /// [touch blocking](Self::enable_touch_blocking) as well to pass taps
    /// through the entire popup. Exit always replays the last drawing.
    pub fn content_interactive(mut self, interactive: bool) -> Self {
        self.interactive = interactive;
        self
    }

    pub fn enable_window_dim(mut self, enabled: bool) -> Self {
        self.dim = enabled;
        self
    }

    /// If false, leave Back and Escape to lower layers or the application.
    pub fn enable_back_handler(mut self, enabled: bool) -> Self {
        self.back = enabled;
        self
    }

    /// Content uses Compose's default tween. Zero applies the change immediately.
    pub fn content_fade(mut self, enter: Duration, exit: Duration) -> Self {
        self.content = [enter, exit];
        self
    }

    /// The backdrop uses sine-out easing independently of the content.
    /// With dimming off, an explicit exit duration keeps an enabled
    /// transparent blocker alive. By default it detaches immediately.
    pub fn dim_fade(mut self, enter: Duration, exit: Duration) -> Self {
        self.backdrop = Some([enter, exit]);
        self
    }

    fn backdrop_active(&self) -> bool {
        self.dim || (self.block && self.backdrop.is_some())
    }

    fn opacity(&self, state: &State, now: f64, animate: bool) -> Vec2 {
        let t = |durations: [Duration; 2]| {
            let duration = durations[usize::from(state.leaving)];
            if !animate || duration.is_zero() {
                1.
            } else {
                ((now - state.since) / duration.as_secs_f64()).clamp(0., 1.) as f32
            }
        };
        let goal = f32::from(!state.leaving);
        vec2(
            egui::lerp(state.from.x..=goal, fade(t(self.content))),
            if self.backdrop_active() {
                let durations = self
                    .backdrop
                    .unwrap_or([300, 150].map(Duration::from_millis));
                egui::lerp(state.from.y..=goal, SinOutEasing.transform(t(durations)))
            } else {
                0.
            },
        )
    }

    /// Use screen coordinates in the supplied Ui. Returns the closure's
    /// result even for disabled content, or None when closed or replaying an exit.
    pub fn show<R>(
        self,
        owner: &Ui,
        visible: &mut bool,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> Option<R> {
        let ctx = owner.ctx();
        let bounds = if self.root {
            ctx.screen_rect()
        } else {
            crate::menus::scaffold_bounds(owner).unwrap_or_else(|| ctx.screen_rect())
        };
        let host = Host::new(ctx, self.id, bounds, false).stacked();
        let key = host.layer.id;
        let input = LayerId::new(host.layer.order, key.with("input"));
        let now = ctx.input(|i| i.time);
        let animate = owner.style().animation_time > 0.;
        let fresh = || State {
            since: now,
            ..Default::default()
        };
        let mut state = match ctx.data_mut(|d| d.remove_temp::<State>(key)) {
            Some(state) => state,
            None if *visible => {
                ctx.move_to_top(host.layer);
                fresh()
            }
            None => return None,
        };
        if self.back {
            if !host.is_open(ctx) {
                Popup::open_id(ctx, self.id);
            }
            host.keep_open(ctx);
            if host.takes_back(ctx) && ctx.input_mut(crate::nav::take_discrete_back) {
                *visible = false;
            }
        } else if host.is_open(ctx) {
            host.close(ctx);
        }
        clear_transform(ctx, input);
        if state.leaving && *visible && self.opacity(&state, now, animate) == Vec2::ZERO {
            state = fresh();
        }

        let mut result = None;
        if !state.leaving && *visible && bounds.is_positive() {
            ctx.set_sublayer(host.layer, input);
            let start = ctx.graphics_mut(|g| g.entry(input).next_idx().0);
            // The detached UI has no parent stack. Forward the current window
            // frame to nested native menus without insetting this overlay.
            let mut info = crate::menus::direction_info(crate::controls::reading_rtl(owner));
            if let Some(frame) = crate::WindowComponentFrame::of(owner) {
                info = frame.attach(info);
            }
            let builder = UiBuilder::new()
                .ui_stack_info(info)
                .layer_id(input)
                .max_rect(bounds)
                .style(owner.style().clone())
                .closable();
            let builder = Squircle::of(owner).attach(builder);
            let close = if self.interactive {
                let mut ui = Ui::new(ctx.clone(), input.id, builder);
                result = Some(content(&mut ui));
                // egui registers the entire root's minimum rectangle on drop.
                // Leave empty space between live children transparent to taps.
                if !self.block {
                    ui.set_clip_rect(egui::Rect::NOTHING);
                }
                ui.should_close()
            } else {
                host.release_focus(&owner.response(), Some(input), false);
                result = Some(super::inert::record_inert_ui(
                    ctx, input, bounds, builder, content,
                ));
                false
            };
            state.rows = Some(RecordedRows::capture(
                ctx,
                input,
                start,
                bounds,
                state.rows.take(),
            ));
            if close {
                *visible = false;
                release_targets(ctx, input);
            }
        }
        if !state.leaving && !*visible {
            host.release_focus(&owner.response(), Some(input), false);
            state.from = self.opacity(&state, now, animate);
            state.leaving = true;
            state.since = now;
        }
        let alpha = self.opacity(&state, now, animate);
        let shifted = ctx.layer_transform_to_global(input).map(|_| input);
        if state.leaving && alpha == Vec2::ZERO {
            host.close(ctx);
            if shifted.is_some() {
                store_popup_with_input(ctx, key, None::<State>, [None; 2], shifted);
            }
            return result;
        }
        if bounds.is_positive() {
            let mut painter = ctx.layer_painter(host.layer).with_clip_rect(bounds);
            if self.dim && alpha.y > 0. {
                painter.rect_filled(
                    bounds,
                    0.,
                    Colors::of(owner).window_dimming.gamma_multiply(alpha.y),
                );
            }
            if self.block && (!state.leaving || alpha.y > 0.) {
                let blocker = Ui::new(
                    ctx.clone(),
                    key,
                    UiBuilder::new().layer_id(host.layer).max_rect(bounds),
                );
                crate::menus::block_popup_background(&blocker, self.id, bounds);
                host.consume_scroll(ctx);
            }
            if alpha.x > 0.
                && let Some(rows) = &mut state.rows
            {
                if state.leaving {
                    rows.refresh(ctx);
                }
                painter.set_opacity(alpha.x);
                let shift = TSTransform::from_translation(bounds.min - rows.host.min);
                replay_rows(&painter, &rows.shapes, bounds, shift);
            }
        }
        if state.leaving || alpha != vec2(1., f32::from(self.backdrop_active())) {
            ctx.request_repaint();
        }
        store_popup_with_input(ctx, key, Some(state), [None; 2], shifted);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{
        CentralPanel, Color32, Context, Event, Frame, Key, Modifiers, PointerButton, RawInput,
        Rect, Sense, Shape, pos2,
    };

    fn run(ctx: &Context, raw: RawInput, mut draw: impl FnMut(&mut Ui)) -> egui::FullOutput {
        ctx.run(raw, |ctx| {
            CentralPanel::default()
                .frame(Frame::NONE)
                .show(ctx, &mut draw);
        })
    }

    #[test]
    fn backdrop_ownership_is_independent_of_color_and_the_live_button() {
        for (block, dim) in [(true, false), (false, true)] {
            let ctx = Context::default();
            ctx.style_mut(|s| s.animation_time = 0.);
            let mut visible = true;
            let page = Rect::from_min_size(pos2(260., 80.), vec2(100., 50.));
            let button = page.translate(vec2(-200., 0.));
            let mut clicks = [0, 0];
            for pos in [page.center(), button.center()] {
                for pressed in [None, Some(true), Some(false)] {
                    let mut raw = RawInput::default();
                    if let Some(pressed) = pressed {
                        raw.events.push(Event::PointerMoved(pos));
                        raw.events.push(Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        });
                    }
                    let _ = run(&ctx, raw, |ui| {
                        let page_hit = ui.interact(page, Id::new("page"), Sense::click());
                        clicks[0] += usize::from(page_hit.clicked());
                        let _ = PopupLayout::new("action")
                            .enable_touch_blocking(block)
                            .enable_window_dim(dim)
                            .show(ui, &mut visible, |ui| {
                                ui.expand_to_include_rect(page);
                                let hit = ui.interact(button, Id::new("button"), Sense::click());
                                if hit.clicked() {
                                    clicks[1] += 1;
                                    ui.close();
                                }
                            });
                    });
                }
            }
            assert_eq!(clicks, [usize::from(!block), 1]);
            assert!(!visible);
        }
    }

    #[test]
    fn covering_a_custom_popup_preserves_scroll_and_releases_child_focus() {
        let ctx = Context::default();
        let mut visible = true;
        let mut scroll_id = None;
        for step in 0..3 {
            let interactive = step != 1;
            let _ = run(&ctx, RawInput::default(), |owner| {
                let radius = owner.style().interaction.interact_radius;
                let layer = PopupLayout::new("scroll")
                    .content_interactive(interactive)
                    .show(owner, &mut visible, |ui| {
                        assert_eq!(ui.is_enabled(), interactive);
                        assert_eq!(
                            ui.style().interaction.interact_radius,
                            if interactive { radius } else { 0. }
                        );
                        let mut list = egui::ScrollArea::vertical().max_height(100.);
                        if step == 0 {
                            list = list.vertical_scroll_offset(64.);
                        }
                        let out = list.show(ui, |ui| ui.set_min_height(400.));
                        assert_eq!(*scroll_id.get_or_insert(out.id), out.id);
                        assert_eq!(out.state.offset.y, 64.);
                        if step < 2 {
                            ui.button("Focus").request_focus();
                        }
                        if !interactive {
                            ui.close();
                        }
                        ui.layer_id()
                    })
                    .unwrap();
                assert!(visible);
                assert_eq!(ctx.memory(|m| m.focused().is_some()), step == 0);
                assert_eq!(ctx.layer_transform_to_global(layer).is_none(), interactive);
                assert_eq!(ctx.style().interaction.interact_radius, radius);
            });
        }
    }

    #[test]
    fn disabled_content_only_blocks_taps_with_a_backdrop_and_exits_without_callbacks() {
        for block in [false, true] {
            let ctx = Context::default();
            ctx.style_mut(|s| s.interaction.interact_radius = 24.);
            let button = Rect::from_center_size(pos2(8., 70.), vec2(14., 12.));
            let mut taps = 0;
            let mut layer = None;
            for (step, pressed) in [None, Some(true), Some(false), None]
                .into_iter()
                .enumerate()
            {
                let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(16., 150.));
                let mut raw = RawInput {
                    screen_rect: Some(screen),
                    time: Some(step as f64 * 0.02),
                    ..Default::default()
                };
                if let Some(pressed) = pressed {
                    let pos = button.center();
                    raw.events.push(Event::PointerMoved(pos));
                    raw.events.push(Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    });
                }
                let exiting = step == 3;
                let mut visible = !exiting;
                let out = run(&ctx, raw, |owner| {
                    let page = owner.interact(button, Id::new("page"), Sense::click());
                    taps += usize::from(page.clicked());
                    let drawn = PopupLayout::new("covered")
                        .content_fade(Duration::ZERO, Duration::from_millis(150))
                        .enable_window_dim(false)
                        .enable_touch_blocking(block)
                        .content_interactive(false)
                        .show(owner, &mut visible, |ui| {
                            assert!(!exiting);
                            layer = Some(ui.layer_id());
                            assert!(ui.input(|i| i.events.is_empty()));
                            let row = ui.interact(button, Id::new("row"), Sense::click());
                            assert!(!row.enabled() && !row.clicked() && !row.contains_pointer());
                            ui.painter().rect_filled(button, 0., Color32::GREEN);
                        });
                    assert_eq!(drawn.is_some(), !exiting);
                });
                let transform = ctx.layer_transform_to_global(layer.unwrap());
                if exiting {
                    assert!(transform.is_none());
                } else {
                    assert!((transform.unwrap() * button).left() > screen.right() + 24.);
                }
                assert!(out.shapes.iter().any(|s| {
                    matches!(&s.shape, Shape::Rect(r) if r.rect == button && r.fill == Color32::GREEN)
                }));
            }
            assert_eq!(taps, usize::from(!block));
        }
    }

    #[test]
    fn nested_window_menu_sees_current_caption_while_outer_popup_keeps_its_bounds() {
        let ctx = Context::default();
        let screen = Rect::from_min_size(pos2(10., 20.), vec2(420., 560.));
        let mut open = true;
        for (interactive, top) in [(true, 32.), (false, 64.), (true, 40.)] {
            let frame = crate::WindowComponentFrame {
                insets: crate::SafeInsets {
                    top,
                    ..Default::default()
                },
                ..Default::default()
            };
            let raw = RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let _ = run(&ctx, raw, |ui| {
                frame.scope(ui, |owner| {
                    let seen = PopupLayout::new("parent")
                        .content_interactive(interactive)
                        .show(owner, &mut open, |ui| {
                            assert_eq!(ui.max_rect(), screen);
                            let trigger = ui.button("Menu");
                            let child = super::super::ListPopup::new_in(ui, &trigger).window(true);
                            assert_eq!(child.host().bounds, screen);
                            child.content_bounds()
                        });
                    assert_eq!(seen, Some(frame.bounds(screen)));
                });
            });
        }
    }

    #[test]
    fn local_host_clips_live_widgets_and_carries_reading_direction_and_corners() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let pane = Rect::from_min_max(pos2(30., 20.), pos2(190., 170.));
        let screen = Rect::from_min_max(pos2(10., 15.), pos2(360., 300.));
        let transform = TSTransform::new(vec2(25., 10.), 2.);
        let expected = (transform * pane).intersect(screen);
        let mut open = true;
        let raw = RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        let out = run(&ctx, raw, |ui| {
            let info =
                crate::menus::direction_info(true).with_tag_value("miuix.scaffold.bounds", pane);
            let owner = ui.new_child(
                Squircle::new(false).attach(UiBuilder::new().max_rect(pane).ui_stack_info(info)),
            );
            ctx.set_transform_layer(owner.layer_id(), transform);
            let trigger = owner.interact(pane, Id::new("trigger"), Sense::click());
            let list = super::super::ListPopup::new_in(&owner, &trigger);
            assert!(list.rtl);
            assert!(!list.rtl(false).rtl);
            let hit = PopupLayout::new("pane")
                .render_in_root_scaffold(false)
                .show(&owner, &mut open, |ui| {
                    assert!(crate::controls::reading_rtl(ui));
                    assert!(!Squircle::of(ui).enabled());
                    ui.painter().rect_filled(screen, 0., Color32::GREEN);
                    ui.interact(screen, Id::new("button"), Sense::click())
                        .interact_rect
                });
            assert_eq!(hit, Some(expected));
        });
        assert!(out.shapes.iter().any(|s| {
            s.clip_rect == expected
                && matches!(&s.shape, Shape::Rect(r) if r.fill == Color32::GREEN)
        }));
    }

    #[test]
    fn an_explicit_transparent_backdrop_can_outlast_the_content() {
        let ctx = Context::default();
        let draw = |time, mut open, block| {
            let id = PopupLayout::new("invisible").id;
            let raw = RawInput {
                time: Some(time),
                ..Default::default()
            };
            let _ = run(&ctx, raw, |ui| {
                let _ = PopupLayout::new("invisible")
                    .enable_window_dim(false)
                    .enable_touch_blocking(block)
                    .dim_fade(Duration::ZERO, Duration::from_millis(300))
                    .content_fade(Duration::ZERO, Duration::ZERO)
                    .show(ui, &mut open, |_| ());
            });
            ctx.viewport(|v| v.prev_pass.widgets.get(id.with("dismiss")).is_some())
        };
        assert!(draw(0., true, true));
        assert!(draw(0.1, false, true));
        assert!(draw(0.2, false, true));
        assert!(!draw(0.3, false, false));
    }

    #[test]
    fn content_and_backdrop_fade_separately_and_reopen_after_both() {
        let ctx = Context::default();
        let frame = |time, mut visible| {
            let mut live = false;
            let input = RawInput {
                time: Some(time),
                ..Default::default()
            };
            let out = run(&ctx, input, |ui| {
                live = PopupLayout::new("fade")
                    .content_fade(Duration::ZERO, Duration::from_millis(200))
                    .dim_fade(Duration::from_millis(100), Duration::from_millis(400))
                    .show(ui, &mut visible, |ui| {
                        ui.painter()
                            .rect_filled(ui.max_rect().shrink(20.), 0., Color32::GREEN);
                    })
                    .is_some();
            });
            let mut layers = [false; 2];
            for shape in out.shapes {
                if let Shape::Rect(r) = shape.shape
                    && r.fill.a() != 0
                {
                    layers[usize::from(r.rect == ctx.screen_rect())] = true;
                }
            }
            (live, layers)
        };
        assert_eq!(frame(0., true), (true, [true, false]));
        assert_eq!(frame(0.11, true), (true, [true, true]));
        assert_eq!(frame(0.12, false), (false, [true, true]));
        assert_eq!(frame(0.34, true), (false, [false, true]));
        assert_eq!(frame(0.54, true), (true, [true, false]));
    }

    #[test]
    fn escape_only_closes_the_top_layer_even_inside_a_scaffold() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut open = [true; 3];
        for expected in [[true; 3], [true, false, true], [false, false, true]] {
            let mut raw = RawInput::default();
            if expected != [true; 3] {
                for pressed in [true, false] {
                    raw.events.push(Event::Key {
                        key: Key::Escape,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    });
                }
            }
            let _ = run(&ctx, raw, |ui| {
                crate::Scaffold::new().show(ui, |ui| {
                    for (index, visible) in open.iter_mut().enumerate() {
                        let _ = PopupLayout::new(index)
                            .render_in_root_scaffold(index == 0)
                            .enable_back_handler(index != 2)
                            .show(ui, visible, |ui| ui.label("Panel"));
                    }
                });
            });
            assert_eq!(open, expected);
        }
    }
}
