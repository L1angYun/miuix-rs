// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from MiuixPopupUtils.kt (Apache-2.0).

use super::{Host, RecordedRows, fade, replay_rows, store_popup_with_input};
use crate::{
    Colors, OverlayMotion, OverlayTransition, Squircle,
    dismiss::OverlayClock,
    glass_popup::{clear_transform, release_targets},
};
use egui::{Id, LayerId, Popup, Ui, UiBuilder, emath::TSTransform};
use std::{hash::Hash, time::Duration};

/// Custom foreground content without a menu surface or automatic outside dismissal.
/// Submit once per frame under a stable id, including during exit. Back and
/// `ui.close()` from interactive content set the visibility flag to false.
/// A reopen waits for both fades to finish. [Self::show] replays the last
/// drawing while closing. [Self::show_with_exit] can redraw it instead.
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
#[must_use = "Call show or show_with_exit every frame"]
pub struct PopupLayout {
    id: Id,
    root: bool,
    block: bool,
    interactive: bool,
    back: bool,
    dim: bool,
    motion: OverlayMotion,
    standard_dim: bool,
}

#[derive(Default, Clone)]
struct State {
    clock: OverlayClock,
    rows: Option<RecordedRows>,
    held_click: bool,
    held_drag: Option<Id>,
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
            motion: OverlayMotion::default(),
            standard_dim: true,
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
    /// input. Defaults to true. When false or the owner is disabled, the
    /// closure still runs with the same widget ids in a disabled UI.
    /// Its `ui.close()` is ignored. Keep application mutations and separate
    /// windows outside the disabled UI.
    ///
    /// Back handling and the backdrop are independent. Disable
    /// [touch blocking](Self::enable_touch_blocking) as well to pass taps
    /// through the entire popup. Exit content is always noninteractive.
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

    /// Customize all four fade curves independently. A later [Self::content_fade]
    /// or [Self::dim_fade] resets only that layer to its standard easing.
    ///
    /// ```
    /// use miuix::{OverlayMotion, OverlayTransition, PopupLayout};
    /// use std::time::Duration;
    /// let ms = Duration::from_millis;
    /// let mut content = OverlayTransition::new(ms(180), ms(110), |t| t * t);
    /// content.exit_easing = |t| t;
    /// let popup = PopupLayout::new("notice").motion(OverlayMotion {
    ///     content,
    ///     dim: Some(OverlayTransition::new(ms(240), ms(90), |t| t.sqrt())),
    /// });
    /// ```
    pub fn motion(mut self, motion: OverlayMotion) -> Self {
        self.standard_dim = motion.dim.is_none();
        self.motion = motion;
        self
    }

    /// Content uses Compose's default tween. Zero applies the change immediately.
    pub fn content_fade(mut self, enter: Duration, exit: Duration) -> Self {
        self.motion.content = OverlayTransition::new(enter, exit, fade);
        self
    }

    /// The backdrop uses sine-out easing independently of the content.
    /// With dimming off, an explicit exit duration keeps an enabled
    /// transparent blocker alive. By default it detaches immediately.
    pub fn dim_fade(mut self, enter: Duration, exit: Duration) -> Self {
        self.motion.dim = Some(OverlayTransition::dim(enter, exit));
        self.standard_dim = true;
        self
    }

    /// Use screen coordinates in the supplied Ui. Returns the closure's
    /// result even for disabled content, or None when closed or replaying an exit.
    /// Reopening immediately after a live `ui.close()` on pointer-down can
    /// return None for one cleanup pass before the replacement receives input.
    pub fn show<R>(
        self,
        owner: &Ui,
        visible: &mut bool,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> Option<R> {
        self.show_inner(owner, visible, content, None::<fn(&mut Ui)>)
    }

    /// Like [Self::show], with a separate drawing callback for the outgoing
    /// content. Supply both closures each pass. At most one runs per call.
    /// A live `ui.close()` keeps that call's drawing and return value.
    ///
    /// During exit, `draw_exit` uses a disabled Ui with the same ids and
    /// isolated input and output. Avoid mutations and separate windows here.
    /// A held press can require one pass of replay before redrawing resumes.
    /// Returns None during exit. Neither callback runs for a lone backdrop.
    /// Keep supplying the outgoing model until `content` runs again, even
    /// when reopening early. No closures are stored between passes.
    ///
    /// ```
    /// fn panel(ui: &miuix::egui::Ui, open: &mut bool, status: &str) {
    ///     let _ = miuix::PopupLayout::new("transfer").show_with_exit(
    ///         ui, open,
    ///         |ui| { if ui.button(status).clicked() { ui.close(); } },
    ///         |ui| { ui.label(status); },
    ///     );
    /// }
    /// ```
    pub fn show_with_exit<R>(
        self,
        owner: &Ui,
        visible: &mut bool,
        content: impl FnOnce(&mut Ui) -> R,
        draw_exit: impl FnOnce(&mut Ui),
    ) -> Option<R> {
        self.show_inner(owner, visible, content, Some(draw_exit))
    }

    fn show_inner<R>(
        self,
        owner: &Ui,
        visible: &mut bool,
        content: impl FnOnce(&mut Ui) -> R,
        draw_exit: Option<impl FnOnce(&mut Ui)>,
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
        let backdrop = self.dim || (self.block && self.motion.dim.is_some());
        let fresh = || State {
            clock: OverlayClock::new(now),
            ..Default::default()
        };
        let stored = ctx.data_mut(|d| d.remove_temp::<State>(key));
        let mut opening = stored.is_none();
        let mut state = match stored {
            Some(state) => state,
            None if *visible => {
                ctx.move_to_top(host.layer);
                fresh()
            }
            None => return None,
        };
        let frame = OverlayClock::frame(ctx);
        let sample = |clock: &mut OverlayClock| {
            clock.sample(
                frame,
                self.motion,
                now,
                animate,
                backdrop,
                self.standard_dim,
            )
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
        if state.clock.leaving && *visible && sample(&mut state.clock).finished {
            state = fresh();
            opening = true;
        }
        let release_press = opening && *visible && defer_for_old_press(ctx, input);
        state.track_press(ctx, input);

        let prepare = || {
            ctx.set_sublayer(host.layer, input);
            let start = ctx.graphics_mut(|g| g.entry(input).next_idx().0);
            let builder = UiBuilder::new()
                .ui_stack_info(crate::window::insets::overlay_info(owner))
                .layer_id(input)
                .max_rect(bounds)
                .style(owner.style().clone())
                .closable();
            (start, Squircle::of(owner).attach(builder))
        };
        let capture =
            |start, previous| Some(RecordedRows::capture(ctx, input, start, bounds, previous));
        let mut result = None;
        let mut previous_ime = None;
        if !release_press && !state.clock.leaving && *visible && bounds.is_positive() {
            let (start, builder) = prepare();
            // Ui::new doesn't inherit the owner's disabled state.
            let close = if self.interactive && owner.is_enabled() {
                let mut ui = Ui::new(ctx.clone(), input.id, builder);
                previous_ime = ctx.output(|o| o.ime);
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
            state.rows = capture(start, state.rows.take());
            if close {
                *visible = false;
                release_targets(ctx, input);
            }
        }
        if !state.clock.leaving && !*visible {
            host.release_focus(&owner.response(), Some(input), false);
            // egui keeps even a missing drag target alive for drag-and-drop.
            // Cancel both an active drag and one still below the threshold.
            if let Some(id) = state.held_drag.take()
                && !ctx.dragging_something_else(id)
                && ctx
                    .read_response(id)
                    .is_some_and(|r| r.layer_id == input && r.is_pointer_button_down_on())
            {
                ctx.stop_dragging();
            }
            // A TextEdit can publish a caret before ui.close(). Even a
            // discarded pass keeps it in PlatformOutput::append. Undo that
            // publication unless focus already moved to another layer.
            if result.is_some() && ctx.memory(|m| m.focused().is_none()) {
                ctx.output_mut(|o| o.ime = previous_ime);
            }
            let current = sample(&mut state.clock);
            state.clock.leave(current);
        }
        let alpha = sample(&mut state.clock);
        // Never run a second body when a live row called ui.close(). Keep
        // queued replacement content out of the outgoing panel, even if its
        // owner has already set visible back to true.
        if let Some(draw_exit) = draw_exit
            && state.clock.leaving
            && result.is_none()
            && state.rows.is_some()
            && alpha.content > 0.
            && bounds.is_positive()
        {
            if std::mem::take(&mut state.held_click) {
                // egui retains a pending click while its id exists, even on
                // a disabled, translated layer. Leave it out for one pass so
                // releasing over a queued replacement cannot activate it.
                ctx.request_discard("Cancel a press on a closing popup");
            } else {
                let (start, builder) = prepare();
                super::inert::record_inert_ui(ctx, input, bounds, builder, draw_exit);
                state.rows = capture(start, state.rows.take());
            }
        }
        let shifted = ctx.layer_transform_to_global(input).map(|_| input);
        if alpha.finished {
            host.close(ctx);
            if shifted.is_some() {
                store_popup_with_input(ctx, key, None::<State>, [None; 2], shifted);
            }
            return result;
        }
        if bounds.is_positive() {
            let mut painter = ctx.layer_painter(host.layer).with_clip_rect(bounds);
            if self.dim && alpha.dim > 0. {
                painter.rect_filled(
                    bounds,
                    0.,
                    Colors::of(owner).window_dimming.gamma_multiply(alpha.dim),
                );
            }
            if self.block && (!state.clock.leaving || !alpha.dim_done) {
                let blocker = Ui::new(
                    ctx.clone(),
                    key,
                    UiBuilder::new().layer_id(host.layer).max_rect(bounds),
                );
                crate::menus::block_popup_background(&blocker, self.id, bounds);
                host.consume_scroll(ctx);
            }
            if alpha.content > 0.
                && let Some(rows) = &mut state.rows
            {
                if state.clock.leaving {
                    rows.refresh(ctx);
                }
                painter.set_opacity(alpha.content);
                let shift = TSTransform::from_translation(bounds.min - rows.host.min);
                replay_rows(&painter, &rows.shapes, bounds, shift);
            }
        }
        if !alpha.settled {
            ctx.request_repaint();
        }
        store_popup_with_input(ctx, key, Some(state), [None; 2], shifted);
        result
    }
}

// A live ui.close() registered its widgets before dismissal. A zero-duration
// exit or a frame gap can leave those ids in egui's hit map when reopening.
// Keep the backdrop, but omit the old ids for one pass to clear the press.
pub(super) fn defer_for_old_press(ctx: &egui::Context, input: LayerId) -> bool {
    let mut buttons = Vec::new();
    let released = ctx.viewport(|v| {
        let widgets = &v.prev_pass.widgets;
        let p = &v.input.pointer;
        // Only an immediate remount can find enabled controls here. Read
        // the actual press owner outside the viewport lock: the pointer
        // might have moved off the button or be held on another panel.
        if p.any_down() && p.could_any_button_be_click() {
            buttons.extend(
                widgets
                    .get_layer(input)
                    .filter(|w| w.enabled && w.sense.senses_click())
                    .map(|w| w.id),
            );
        }
        v.interact_widgets
            .clicked
            .and_then(|id| widgets.get(id))
            .is_some_and(|w| w.layer_id == input)
    });
    let defer = released
        || buttons.into_iter().any(|id| {
            ctx.read_response(id)
                .is_some_and(|r| r.is_pointer_button_down_on())
        });
    if defer {
        ctx.request_discard("Release the previous popup's press");
        if !ctx.will_discard() {
            ctx.request_repaint();
        }
    }
    defer
}

impl State {
    // Capture the actual press targets. Hover can move elsewhere or the
    // owner can disable the panel before dismissal. A click and a drag can
    // belong to different layers (e.g. a button above a scroll area).
    fn track_press(&mut self, ctx: &egui::Context, input: LayerId) {
        ctx.viewport(|v| {
            let pointer = &v.input.pointer;
            if !pointer.any_down() || pointer.any_released() {
                self.held_click = false;
                self.held_drag = None;
            }
            if pointer.any_down() && pointer.any_pressed() {
                self.held_click |= v.hits.click.is_some_and(|w| w.layer_id == input);
                if self.held_drag.is_none() {
                    self.held_drag = v.hits.drag.filter(|w| w.layer_id == input).map(|w| w.id);
                }
            }
            self.held_click &= pointer.could_any_button_be_click();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{
        CentralPanel, Color32, Context, Event, Frame, Key, Modifiers, PointerButton, RawInput,
        Rect, Sense, Shape, pos2, vec2,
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
    fn disabling_the_owner_or_the_content_leaves_keyboard_ime_and_wheel_to_the_page() {
        for disabled_owner in [false, true] {
            let ctx = Context::default();
            let mut visible = true;
            let raw = RawInput {
                events: vec![
                    Event::Key {
                        key: Key::Escape,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    },
                    Event::Ime(egui::ImeEvent::Commit("abc".into())),
                    Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: vec2(0., -8.),
                        modifiers: Modifiers::NONE,
                    },
                ],
                ..Default::default()
            };
            let _ = run(&ctx, raw, |ui| {
                let page = ui.button("Page");
                page.request_focus();
                let ime = egui::output::IMEOutput {
                    rect: page.rect,
                    cursor_rect: page.rect,
                };
                ctx.output_mut(|o| o.ime = Some(ime));
                let wheel = ctx.input(|i| i.raw_scroll_delta);
                assert_ne!(wheel, egui::Vec2::ZERO);
                ui.add_enabled_ui(!disabled_owner, |ui| {
                    crate::WindowInsets::new([0, 28, 0, 0], [0; 4]).scope(ui, |owner| {
                        PopupLayout::new("covered menu")
                            .content_interactive(disabled_owner)
                            .enable_back_handler(false)
                            .enable_touch_blocking(false)
                            .show(owner, &mut visible, |ui| {
                                assert_eq!(crate::WindowInsets::safe_insets(ui).top, 28.);
                                assert!(
                                    !ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
                                );
                                ui.input(|i| {
                                    assert!(i.events.is_empty() && i.raw.events.is_empty());
                                    assert_eq!(i.raw_scroll_delta, egui::Vec2::ZERO);
                                    assert_eq!(i.smooth_scroll_delta, egui::Vec2::ZERO);
                                });
                                assert!(!ui.is_enabled());
                                ui.button("Covered").request_focus();
                                ui.output_mut(|o| o.ime = None);
                                ui.close();
                            })
                            .unwrap();
                    });
                });
                assert!(visible);
                assert_eq!(ctx.memory(|m| m.focused()), Some(page.id));
                assert_eq!(ctx.output(|o| o.ime), Some(ime));
                ctx.input(|i| {
                    assert!(i.key_pressed(Key::Escape));
                    assert!(i.events.iter().any(|e| matches!(e, Event::Ime(_))));
                    assert_eq!(i.raw_scroll_delta, wheel);
                });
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
    fn a_custom_dim_curve_cannot_drop_the_blocker_or_reopen_early() {
        let ctx = Context::default();
        let draw = |time, mut open, block| {
            let mut live = false;
            let blocker = PopupLayout::new("plateau").id.with("dismiss");
            let raw = RawInput {
                time: Some(time),
                ..Default::default()
            };
            let _ = run(&ctx, raw, |ui| {
                live = PopupLayout::new("plateau")
                    .motion(OverlayMotion {
                        dim: Some(OverlayTransition::new(
                            Duration::ZERO,
                            Duration::from_millis(500),
                            |_| 1.,
                        )),
                        ..Default::default()
                    })
                    .content_fade(Duration::ZERO, Duration::ZERO)
                    .enable_touch_blocking(block)
                    .show(ui, &mut open, |_| ())
                    .is_some();
            });
            let blocked = ctx.viewport(|v| v.prev_pass.widgets.get(blocker).is_some());
            (live, blocked)
        };
        assert_eq!(draw(0., true, true), (true, true));
        assert_eq!(draw(0.125, false, true), (false, true));
        assert_eq!(draw(0.25, true, true), (false, true));
        assert_eq!(draw(0.375, true, false), (false, false));
        assert_eq!(draw(0.625, true, true), (true, true));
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
    fn live_exit_draws_one_body_per_pass_and_waits_for_the_backdrop_before_reopening() {
        use std::cell::Cell;
        let ctx = Context::default();
        ctx.options_mut(|o| o.max_passes = 1.try_into().unwrap());
        let slot = Cell::new(None);
        let interactive = Cell::new(false);
        let draw = |time, target, close, live: &'static str, exit: Option<&'static str>| {
            let mut visible = target;
            let mut calls = [0, 0];
            let mut result = None;
            let raw = RawInput {
                time: Some(time),
                ..Default::default()
            };
            let out = run(&ctx, raw, |owner| {
                let popup = PopupLayout::new("live exit")
                    .content_interactive(interactive.get())
                    .content_fade(Duration::ZERO, Duration::from_millis(200))
                    .dim_fade(Duration::ZERO, Duration::from_millis(400));
                let label = |ui: &mut Ui, text: &'static str| {
                    let id = ui.label(text).id;
                    assert_eq!(slot.replace(Some(id)).unwrap_or(id), id);
                };
                let [normal, closing] = &mut calls;
                let body = |ui: &mut Ui| {
                    *normal += 1;
                    assert_eq!(ui.is_enabled(), interactive.get());
                    label(ui, live);
                    if close {
                        ui.close();
                    }
                    7
                };
                result = if let Some(text) = exit {
                    popup.show_with_exit(owner, &mut visible, body, |ui| {
                        *closing += 1;
                        assert!(!ui.is_enabled());
                        label(ui, text);
                        ui.close();
                    })
                } else {
                    popup.show(owner, &mut visible, body)
                };
            });
            assert_eq!(result, (calls[0] == 1).then_some(7));
            assert_eq!(visible, target && !close);
            let text = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    Shape::Text(t) => Some(t.galley.text()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join(",");
            (calls, text)
        };
        let check = |time, target, close, body, exit, calls, text: &str| {
            let (actual, painted) = draw(time, target, close, body, exit);
            assert_eq!(actual, calls);
            assert_eq!(painted, text);
        };
        check(0., true, false, "Covered", Some("Skip"), [1, 0], "Covered");
        interactive.set(true);
        check(0.1, true, false, "Old", None, [1, 0], "Old");
        check(0.2, true, true, "Done", Some("Skip"), [1, 0], "Done");
        check(0.22, false, false, "New", Some("One"), [0, 1], "One");
        check(0.26, true, false, "New", Some("Two"), [0, 1], "Two");
        check(0.3, true, false, "New", None, [0, 0], "Two");
        check(0.48, true, false, "New", Some("Skip"), [0, 0], "");
        check(0.62, true, false, "New", Some("Skip"), [1, 0], "New");
        check(0.65, false, false, "New", Some("End"), [0, 1], "End");
    }

    #[test]
    fn stacked_live_exit_cancels_a_held_press_and_passes_new_taps_only_when_unblocked() {
        for (block, passes) in [(false, 1usize), (true, 1), (false, 2), (true, 2)] {
            let ctx = Context::default();
            ctx.options_mut(|o| o.max_passes = passes.try_into().unwrap());
            let rect = Rect::from_center_size(pos2(90., 80.), vec2(100., 48.));
            let mut bottom = true;
            let top_button = Id::new("upper action");
            let mut draw = |time, mut visible, pressed: Option<bool>| {
                let mut input = RawInput {
                    time: Some(time),
                    ..Default::default()
                };
                if let Some(pressed) = pressed {
                    input.events.push(Event::PointerMoved(rect.center()));
                    input.events.push(Event::PointerButton {
                        pos: rect.center(),
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    });
                }
                let mut taps = [false; 2];
                let out = run(&ctx, input, |owner| {
                    taps[0] |= PopupLayout::new("lower")
                        .content_fade(Duration::ZERO, Duration::ZERO)
                        .show(owner, &mut bottom, |ui| {
                            ui.label("Lower");
                            ui.interact(rect, Id::new("lower action"), Sense::click())
                                .clicked()
                        })
                        .unwrap();
                    taps[1] |= PopupLayout::new("upper")
                        .enable_touch_blocking(block)
                        .content_interactive(time != 0.015)
                        .content_fade(Duration::ZERO, Duration::from_millis(100))
                        .dim_fade(Duration::ZERO, Duration::from_millis(100))
                        .show_with_exit(
                            owner,
                            &mut visible,
                            |ui| {
                                ui.label("Upper");
                                let row = ui.interact(rect, top_button, Sense::click());
                                if pressed == Some(true) {
                                    assert!(row.is_pointer_button_down_on());
                                }
                                row.clicked()
                            },
                            |ui| {
                                let row = ui.interact(rect, top_button, Sense::click());
                                assert!(!row.enabled() && !row.clicked());
                                ui.label("Leaving");
                            },
                        )
                        .unwrap_or(false);
                });
                let mut labels = out.shapes.iter().filter_map(|s| match &s.shape {
                    Shape::Text(t) => Some(t.galley.text()),
                    _ => None,
                });
                assert_eq!(labels.next(), Some("Lower"));
                let upper = labels.next().unwrap();
                assert!(matches!(upper, "Upper" | "Leaving"));
                (taps, upper == "Leaving")
            };
            let none = [false; 2];
            assert_eq!(draw(0., true, None), (none, false));
            assert_eq!(draw(0.01, true, Some(true)), (none, false));
            // Being covered can disable and translate the old button, but
            // egui still associates the held press with that same id.
            if !block {
                assert_eq!(draw(0.015, true, None), (none, false));
            }
            assert_eq!(draw(0.02, false, None), (none, passes == 2));
            assert_eq!(draw(0.04, true, None), (none, true));
            // The same id now represents a new action. The old press must die.
            assert_eq!(draw(0.15, true, Some(false)), (none, false));
            assert_eq!(draw(0.20, false, None), (none, true));
            assert_eq!(draw(0.21, false, Some(true)), (none, true));
            assert_eq!(draw(0.22, false, Some(false)), ([!block, false], true));
            assert_eq!(draw(0.35, true, None), (none, false));
            assert_eq!(draw(0.36, true, Some(true)), (none, false));
            assert_eq!(draw(0.37, true, Some(false)), ([false, true], false));
        }
    }

    #[test]
    fn closing_on_press_does_not_activate_the_immediate_replacement() {
        for (passes, exit) in [(1usize, 0), (2, 0), (3, 0), (1, 50), (2, 50)] {
            for release_on_reopen in [true, false] {
                let ctx = Context::default();
                ctx.options_mut(|o| o.max_passes = passes.try_into().unwrap());
                let rect = Rect::from_center_size(pos2(80., 70.), vec2(100., 42.));
                let mut replacement = false;
                let mut visible = true;
                let mut draw = |time, pressed: Option<bool>| {
                    let mut raw = RawInput {
                        time: Some(time),
                        ..Default::default()
                    };
                    if let Some(pressed) = pressed {
                        raw.events.push(Event::PointerMoved(rect.center()));
                        raw.events.push(Event::PointerButton {
                            pos: rect.center(),
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        });
                    }
                    let mut taps = 0;
                    let mut shown = false;
                    let _ = run(&ctx, raw, |owner| {
                        let popup = PopupLayout::new("replace")
                            .enable_window_dim(false)
                            .content_fade(Duration::ZERO, Duration::from_millis(exit));
                        popup.show(owner, &mut visible, |ui| {
                            let row = ui.interact(rect, Id::new("action"), Sense::click());
                            if replacement {
                                shown = true;
                                taps += usize::from(row.clicked());
                            } else if row.is_pointer_button_down_on() {
                                ui.close();
                            }
                        });
                        // An owner can open another action as soon as the
                        // first one closes, even within a retried frame.
                        if !visible {
                            replacement = true;
                            visible = true;
                        }
                    });
                    (replacement, shown, taps)
                };
                assert_eq!(draw(0., None), (false, false, 0));
                assert_eq!(draw(0.01, Some(true)), (true, passes == 3, 0));
                // The next frame can fall beyond the entire exit animation.
                let released = release_on_reopen.then_some(false);
                assert_eq!(draw(0.08, released), (true, passes > 1, 0));
                assert_eq!(
                    draw(0.09, released.is_none().then_some(false)),
                    (true, true, 0)
                );
                assert_eq!(draw(0.10, Some(true)), (true, true, 0));
                assert_eq!(draw(0.11, Some(false)), (true, true, 1));
            }
        }
    }

    #[test]
    fn reopening_does_not_inherit_a_drag_or_cancel_a_drag_on_the_page() {
        for (inside, started) in [(true, true), (true, false), (false, true)] {
            let ctx = Context::default();
            ctx.options_mut(|o| o.max_passes = 1.try_into().unwrap());
            let id = Id::new("slider");
            let rect = Rect::from_center_size(pos2(90., 80.), vec2(100., 48.));
            let draw = |time, mut visible, moved, pressed: Option<bool>| {
                let pos = rect.center() + vec2(if moved { 24. } else { 0. }, 0.);
                let mut raw = RawInput {
                    time: Some(time),
                    events: vec![Event::PointerMoved(pos)],
                    ..Default::default()
                };
                if let Some(pressed) = pressed {
                    raw.events.push(Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    });
                }
                let mut active = false;
                let _ = run(&ctx, raw, |owner| {
                    let slider = |ui: &Ui| {
                        let hit = ui.interact(rect, id, Sense::click_and_drag());
                        hit.dragged() || hit.drag_stopped() || hit.is_pointer_button_down_on()
                    };
                    if !inside {
                        active = slider(owner);
                    }
                    PopupLayout::new("panel")
                        .enable_touch_blocking(false)
                        .enable_window_dim(false)
                        .content_fade(Duration::ZERO, Duration::from_millis(100))
                        .show_with_exit(
                            owner,
                            &mut visible,
                            |ui| {
                                if inside {
                                    active = slider(ui);
                                }
                            },
                            |ui| {
                                if inside {
                                    let _ = slider(ui);
                                }
                            },
                        );
                });
                active
            };
            assert!(!draw(0., true, false, None));
            assert!(draw(0.01, true, false, Some(true)));
            assert!(draw(0.02, true, started, None));
            assert_eq!(ctx.dragged_id(), started.then_some(id));
            assert_eq!(draw(0.03, false, started, None), !inside);
            assert_eq!(ctx.dragged_id(), (!inside).then_some(id));
            assert_eq!(draw(0.15, true, true, None), !inside);
            assert_eq!(draw(0.16, true, true, Some(false)), !inside);
        }
    }

    #[test]
    fn closing_editor_does_not_publish_a_stale_caret_on_a_retry_or_single_pass() {
        for passes in [1usize, 2] {
            let ctx = Context::default();
            ctx.options_mut(|o| o.max_passes = passes.try_into().unwrap());
            let mut visible = true;
            let editor = Id::new("popup editor");
            let mut text = String::from("draft");
            let mut calls = [0, 0];
            let out = run(&ctx, RawInput::default(), |owner| {
                let [live, exit] = &mut calls;
                let ticket = String::from("accepted");
                let closing = String::from("leaving");
                let was_visible = visible;
                let value = PopupLayout::new("edit")
                    .content_fade(Duration::ZERO, Duration::from_millis(200))
                    .show_with_exit(
                        owner,
                        &mut visible,
                        |ui| {
                            *live += 1;
                            ctx.memory_mut(|m| m.request_focus(editor));
                            ui.add(egui::TextEdit::singleline(&mut text).id(editor));
                            assert!(ctx.output(|o| o.ime.is_some()));
                            ui.close();
                            ticket
                        },
                        |ui| {
                            *exit += 1;
                            ui.label(closing);
                            ui.close();
                        },
                    );
                assert_eq!(value.as_deref(), was_visible.then_some("accepted"));
            });
            assert!(!visible);
            assert_eq!(calls, [1, passes - 1]);
            assert_eq!(ctx.memory(|m| m.focused()), None);
            assert_eq!(out.platform_output.ime, None);
        }
    }

    #[test]
    fn closing_popup_keeps_the_page_editor_and_reopens_after_a_frame_gap() {
        let ctx = Context::default();
        ctx.options_mut(|o| o.max_passes = 1.try_into().unwrap());
        let page = Id::new("page editor");
        let mut text = String::from("page");
        for time in [0., 10.] {
            let mut visible = true;
            let raw = RawInput {
                time: Some(time),
                ..Default::default()
            };
            let out = run(&ctx, raw, |owner| {
                ctx.memory_mut(|m| m.request_focus(page));
                owner.add(egui::TextEdit::singleline(&mut text).id(page));
                let popup = PopupLayout::new("notice")
                    .content_fade(Duration::ZERO, Duration::from_millis(200));
                let value = if time == 0. {
                    popup.show(owner, &mut visible, |ui| ui.close())
                } else {
                    popup.show_with_exit(owner, &mut visible, |_| (), |_| panic!("expired exit"))
                };
                assert_eq!(value, Some(()));
            });
            assert_eq!(visible, time != 0.);
            assert_eq!(ctx.memory(|m| m.focused()), Some(page));
            assert!(out.platform_output.ime.is_some());
        }
    }

    #[test]
    fn recreating_a_viewport_drops_the_old_exit_before_the_new_body() {
        use egui::ViewportId;
        let ctx = Context::default();
        ctx.set_embed_viewports(false);
        ctx.options_mut(|o| o.max_passes = 1.try_into().unwrap());
        let child = ViewportId::from_hash_of("dialog");
        let create = || {
            let _ = ctx.run(RawInput::default(), |ctx| {
                ctx.show_viewport_deferred(child, Default::default(), |_, _| {});
            });
        };
        let draw = |time, mut visible, text: &'static str| {
            let mut raw = RawInput {
                viewport_id: child,
                time: Some(time),
                ..Default::default()
            };
            raw.viewports.entry(child).or_default().parent = Some(ViewportId::ROOT);
            let mut current = None;
            let output = run(&ctx, raw, |ui| {
                current = PopupLayout::new("live exit")
                    .content_fade(Duration::ZERO, Duration::from_secs(1))
                    .show_with_exit(
                        ui,
                        &mut visible,
                        |ui| {
                            ui.label(text);
                            ui.layer_id()
                        },
                        |ui| {
                            ui.label("Leaving");
                        },
                    );
            });
            let labels = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    Shape::Text(t) => Some(t.galley.text()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(labels, [if visible { text } else { "Leaving" }]);
            current
        };
        create();
        let layer = draw(0., true, "Old").unwrap();
        assert!(draw(0.1, false, "Old").is_none());
        assert!(ctx.layer_transform_to_global(layer).is_some());
        let _ = ctx.run(RawInput::default(), |_| {});
        assert!(ctx.layer_transform_to_global(layer).is_none());
        create();
        assert_eq!(draw(0.2, true, "New"), Some(layer));
    }

    #[test]
    fn a_queued_reopen_samples_each_curve_once_even_across_a_sizing_pass() {
        use std::cell::Cell;
        thread_local! {
            static CONTENT: Cell<usize> = const { Cell::new(0) };
            static DIM: Cell<usize> = const { Cell::new(0) };
        }
        let ctx = Context::default();
        let exit = Duration::from_millis(500);
        let motion = OverlayMotion {
            content: OverlayTransition::new(Duration::ZERO, exit, |t| {
                CONTENT.set(CONTENT.get() + 1);
                t
            }),
            dim: Some(OverlayTransition::new(Duration::ZERO, exit, |t| {
                DIM.set(DIM.get() + 1);
                t
            })),
        };
        let draw = |time, mut visible, retry| {
            let raw = RawInput {
                time,
                ..Default::default()
            };
            let mut calls = 0;
            let out = run(&ctx, raw, |ui| {
                let _ = PopupLayout::new("notice")
                    .motion(motion)
                    .show(ui, &mut visible, |_| calls += 1);
                if retry && ui.ctx().current_pass_index() == 0 {
                    ui.ctx().request_discard("measure page");
                }
            });
            if retry {
                assert_eq!(out.platform_output.num_completed_passes, 2);
            }
            calls
        };
        assert_eq!(draw(Some(0.), true, false), 1);
        assert_eq!(draw(Some(0.25), false, false), 0);
        assert_eq!(draw(Some(0.5), true, true), 0);
        assert_eq!((CONTENT.get(), DIM.get()), (1, 1));
        // Without a supplied clock egui advances time on every sizing pass.
        assert_eq!(draw(None, true, true), 0);
        assert_eq!((CONTENT.get(), DIM.get()), (2, 2));
        assert_eq!(draw(Some(0.75), true, false), 1);
    }

    #[test]
    fn standard_dim_fades_release_blocking_and_back_when_the_sine_rounds_to_zero_opacity() {
        let variants: [fn(PopupLayout) -> PopupLayout; 4] = [
            |popup| popup,
            |popup| popup.motion(OverlayMotion::default()),
            |popup| popup.dim_fade(Duration::ZERO, Duration::from_millis(150)),
            |popup| {
                popup
                    .enable_window_dim(false)
                    .dim_fade(Duration::ZERO, Duration::from_millis(150))
            },
        ];
        for configure in variants {
            let ctx = Context::default();
            let draw = |time, mut visible| {
                let raw = RawInput {
                    time: Some(time),
                    ..Default::default()
                };
                let id = PopupLayout::new("default").id;
                let _ = run(&ctx, raw, |ui| {
                    let _ = configure(PopupLayout::new("default"))
                        .content_fade(Duration::ZERO, Duration::ZERO)
                        .show(ui, &mut visible, |_| ());
                });
                let blocked =
                    ctx.viewport(|v| v.prev_pass.widgets.get(id.with("dismiss")).is_some());
                (blocked, Popup::is_id_open(&ctx, id))
            };
            assert_eq!(draw(0., true), (true, true));
            assert_eq!(draw(0.5, false), (true, true));
            assert_eq!(draw(0.64, false), (true, true));
            // The old layout used the actual f32 dim opacity as the hit guard.
            assert_eq!(crate::SinOutEasing.transform(0.14999 / 0.15), 1.);
            assert_eq!(draw(0.64999, false), (false, false));
        }
    }

    #[test]
    fn a_sizing_pass_cannot_finish_an_exit_or_reopen_before_the_next_frame() {
        for reopen in [false, true] {
            for retry in [false, true] {
                let ctx = Context::default();
                let id = PopupLayout::new("deadline").id;
                let draw = |time, mut visible, measure| {
                    let mut calls = 0;
                    let raw = RawInput {
                        time,
                        predicted_dt: 0.02,
                        ..Default::default()
                    };
                    let out = run(&ctx, raw, |ui| {
                        let _ = PopupLayout::new("deadline")
                            .content_fade(Duration::ZERO, Duration::ZERO)
                            .dim_fade(Duration::ZERO, Duration::from_millis(150))
                            .show(ui, &mut visible, |_| calls += 1);
                        if measure && ui.ctx().current_pass_index() == 0 {
                            ui.ctx().request_discard("remeasure sheet title");
                        }
                    });
                    assert_eq!(
                        out.platform_output.num_completed_passes,
                        1 + usize::from(measure)
                    );
                    let blocked =
                        ctx.viewport(|v| v.prev_pass.widgets.get(id.with("dismiss")).is_some());
                    (calls, blocked, Popup::is_id_open(&ctx, id))
                };
                assert_eq!(draw(Some(0.), true, false), (1, true, true));
                draw(Some(0.5), false, false);
                draw(Some(0.62), false, false);
                // 140 ms into a 150 ms exit. A second pass would report 160 ms.
                assert_eq!(draw(None, reopen, retry), (0, true, true));
                assert_eq!(
                    draw(Some(0.7), reopen, false),
                    (usize::from(reopen), reopen, reopen)
                );
            }
        }
    }

    #[test]
    fn first_nested_owner_hands_back_to_parent_and_scene_removal_leaves_no_input() {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let parent = PopupLayout::new("parent").id;
        let child = PopupLayout::new("child").id;
        let mut outer = true;
        let mut inner = true;
        let escape = || RawInput {
            events: [true, false]
                .map(|pressed| Event::Key {
                    key: Key::Escape,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
                .to_vec(),
            ..Default::default()
        };
        for (raw, top) in [(RawInput::default(), child), (escape(), parent)] {
            let _ = run(&ctx, raw, |ui| {
                let _ = PopupLayout::new("parent")
                    .motion(OverlayMotion::default())
                    .show(ui, &mut outer, |ui| {
                        let _ = PopupLayout::new("child")
                            .motion(OverlayMotion::default())
                            .show(ui, &mut inner, |ui| ui.label("Child"));
                    });
            });
            assert!(Popup::is_id_open(&ctx, top));
            assert!(outer);
            assert_eq!(inner, top == child);
        }
        // Navigate away without giving the parent a final hide pass.
        let _ = run(&ctx, RawInput::default(), |_| {});
        assert!(!Popup::is_any_open(&ctx));
        assert!(ctx.data(|d| {
            [parent, child]
                .into_iter()
                .all(|id| d.get_temp::<State>(id).is_none())
        }));
        outer = false;
        let _ = run(&ctx, escape(), |ui| {
            let hidden =
                PopupLayout::new("parent").show(ui, &mut outer, |_| panic!("hidden content"));
            assert!(hidden.is_none());
            assert!(ui.input(|i| i.key_pressed(Key::Escape)));
        });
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
