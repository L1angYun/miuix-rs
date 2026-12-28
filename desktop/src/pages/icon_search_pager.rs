// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the Apache-2.0 component/SuperSearchBar.kt and SearchStatus.kt.

use super::{Pages, icon_action, keyboard_back};
use egui::{
    Align, Align2, Color32, Context, Frame, Id, Layout, Margin, Modal, PointerButton, Rect, Sense,
    TextEdit, Ui, UiBuilder, Vec2, pos2, vec2,
};
use miuix::{
    Colors, SearchClearButton, Symbol,
    geometry::fill_squircle,
    typography::{TextStyle, TextStyles, paint_galley, platform_dp},
};

const HEIGHT: f32 = 45.;
const MARGIN: f32 = 12.;
const BOTTOM: f32 = 6.;
const COLLAPSED_TITLE: f32 = 56.;
const TITLE: &str = "Search icons";

#[derive(Clone, Copy)]
struct Viewport {
    bounds: Rect,
    inset: f32,
    header: f32,
}

#[derive(Default)]
pub(super) struct SearchPager {
    viewport: Option<Viewport>,
    search_insets: Option<(f32, f32)>,
    pub(super) layer: Option<(u64, egui::LayerId)>,
    pub(super) opaque: Option<Rect>,
    inline_top: Option<f32>,
    padding: f32,
    motion: Option<Motion>,
}

#[derive(Clone, Copy, Default)]
struct Sample {
    position: f32,
    alpha: f32,
    cancel: f32,
}

#[derive(Clone, Copy, Default)]
struct Motion {
    start: f64,
    expanding: bool,
    focus_pending: bool,
    escape: miuix::SearchEscape,
    from: Sample,
}

// Compose's LinearOutSlowIn and FastOutSlowIn share the last control point.
fn ease(t: f32, x1: f32) -> f32 {
    if t <= 0. || t >= 1. {
        return t.clamp(0., 1.);
    }
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..15 {
        let u = (lo + hi) * 0.5;
        let v = 1. - u;
        if 3. * u * v * (v * x1 + u * 0.2) + u * u * u < t {
            lo = u;
        } else {
            hi = u;
        }
    }
    let u = (lo + hi) * 0.5;
    u * u * (3. - 2. * u)
}

impl Motion {
    fn sample(&self, now: f64, animate: bool) -> Sample {
        let elapsed = if animate {
            (now - self.start).max(0.) as f32
        } else {
            1.
        };
        let blend = |from, progress| egui::lerp(from..=f32::from(self.expanding), progress);
        let t = 20. * elapsed;
        Sample {
            position: blend(self.from.position, ease(elapsed / 0.3, 0.)),
            alpha: blend(self.from.alpha, ease(elapsed / 0.2, 0.4)),
            cancel: blend(
                self.from.cancel,
                if elapsed >= 0.3 {
                    1.
                } else {
                    1. - (1. + t) * (-t).exp()
                },
            ),
        }
    }

    fn target(&mut self, expanded: bool, now: f64, animate: bool) {
        if self.expanding != expanded {
            self.from = self.sample(now, animate);
            self.expanding = expanded;
            self.focus_pending = expanded;
            self.escape = Default::default();
            self.start = now;
        }
    }
}

impl SearchPager {
    pub(super) fn area(&self, screen: Rect) -> (Rect, f32, f32) {
        let (bounds, inset) = self.viewport.map_or((screen, 0.), |v| (v.bounds, v.inset));
        let (safe_top, search_top) = self.search_insets.unwrap_or((inset, 0.));
        (bounds, safe_top, search_top)
    }

    pub(super) fn grid_clearance(&self, glass: bool) -> f32 {
        match self.viewport {
            Some(v) if v.header > 0. => {
                v.inset + 72. + if glass { 0. } else { HEIGHT + 2. * BOTTOM }
            }
            _ => 72.,
        }
    }
}

impl Pages {
    /// The top bar's minimum padding is independent of the host safe area.
    pub(crate) fn icon_search_insets(&mut self, safe_top: f32, search_top: f32) {
        self.search_pager.search_insets = Some((safe_top, search_top));
    }

    pub(crate) fn icon_search_layer(&self, ctx: &Context) -> Option<egui::LayerId> {
        let (pass, layer) = self.search_pager.layer?;
        (pass == ctx.cumulative_pass_nr()).then_some(layer)
    }

    pub fn icon_viewport(&mut self, bounds: Rect, inset: f32, header: f32) {
        self.search_pager.viewport = Some(Viewport {
            bounds,
            inset,
            header,
        });
    }

    /// Measured pinned search slot shared by the launcher and scrollbar.
    pub(crate) fn icon_search_rect(&self, scroll_y: f32) -> Option<Rect> {
        let v = self.search_pager.viewport?;
        if v.header <= 0. || self.glass_top {
            return None;
        }
        let travel = (v.header - v.inset - COLLAPSED_TITLE).max(0.);
        let offset = scroll_y.clamp(0., travel);
        let fraction = if travel > 0. { offset / travel } else { 1. };
        let origin = v.bounds.min + vec2(0., v.header - offset);
        let height = MARGIN * (1. - fraction) + HEIGHT + 2. * BOTTOM;
        Some(Rect::from_min_size(origin, vec2(v.bounds.width(), height)))
    }

    /// Draw the regular top bar's bottom content after the scrolling page.
    pub fn icon_search_bar(&mut self, ui: &mut Ui, scroll_y: f32) {
        if let Some(rect) = self.icon_search_rect(scroll_y) {
            self.search_launcher(ui, rect);
        }
    }

    pub(super) fn reserve_icon_search_bar(&mut self, ui: &mut Ui) {
        let height = MARGIN + HEIGHT + 2. * BOTTOM;
        if let Some(v) = self.search_pager.viewport {
            if v.header > 0. {
                ui.add_space(height);
            }
        } else {
            // A standalone catalog has no host app bar.
            let (rect, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
            self.search_launcher(ui, rect);
        }
    }

    fn search_launcher(&mut self, ui: &mut Ui, outer: Rect) {
        // The launcher is measured after the overlay. Crossing the compact
        // breakpoint can change its padding while the field is already open.
        let padding = (outer.height() - HEIGHT - 2. * BOTTOM).clamp(0., MARGIN);
        let changed = self.search_pager.padding != padding
            || self.search_pager.inline_top != Some(outer.top());
        self.search_pager.inline_top = Some(outer.top());
        self.search_pager.padding = padding;
        if self.searching || self.search_pager.motion.is_some() {
            if changed {
                ui.ctx()
                    .request_discard("Reflow the open icon search from its new launcher");
                if !ui.ctx().will_discard() {
                    ui.ctx().request_repaint();
                }
            }
            return;
        }
        let rect = Rect::from_min_size(
            outer.min + vec2(MARGIN, padding),
            vec2((outer.width() - 2. * MARGIN).max(1.), HEIGHT),
        );
        let colors = Colors::of(ui);
        ui.painter().rect_filled(outer, 0., colors.surface);
        capsule(ui, rect, colors);
        search_hint(ui, rect, colors, TextStyles::of(ui).main);
        // The collapsed input is decorative. Its parent is the only tab stop.
        let launch = icon_action(ui, outer, Id::new("icon.search.launch"), TITLE);
        if launch.clicked() && self.preview.is_none() {
            launch.surrender_focus();
            self.toggle_search();
            ui.ctx().request_repaint();
        }
    }

    pub(super) fn plain_search(&mut self, ctx: &Context) -> bool {
        self.search_pager.opaque = None;
        if !self.searching && self.search_pager.motion.is_none() {
            return false;
        }
        let id = Id::new("icon.search.pager");
        let edit_id = id.with("query");
        let now = ctx.input(|i| i.time);
        let animate = ctx.style().animation_time > 0.;
        let mut motion = self.search_pager.motion.unwrap_or_default();
        if self.searching && !motion.expanding {
            TextEdit::store_state(ctx, edit_id, Default::default());
        }
        motion.target(self.searching, now, animate);
        let sample = motion.sample(now, animate);
        if !self.searching && sample.position <= 0. {
            self.search_pager.motion = None;
            ctx.memory_mut(|m| m.surrender_focus(edit_id));
            TextEdit::store_state(ctx, edit_id, Default::default());
            ctx.request_repaint();
            return false;
        }

        let screen = ctx.screen_rect();
        let (mut bounds, safe_top, search_top) = self.search_pager.area(screen);
        // appPageSearchInsets moves the whole page. Subtract that offset
        // from the launch position so the field still starts on its capsule.
        let density = ctx.pixels_per_point();
        let clearance = (search_top * density).round() / density;
        bounds.min.y += clearance.min(bounds.height());
        self.search_pager.opaque = (sample.alpha >= 1.).then_some(bounds.intersect(screen));
        let padding = self.search_pager.padding;
        let end = safe_top + MARGIN;
        let start = self
            .search_pager
            .inline_top
            .map_or(end, |y| (y - bounds.top()).max(0.));
        let top = bounds.top() + egui::lerp(start..=end, sample.position) + padding;
        let ready = self.searching && sample.position >= 1.;
        let results_alpha = ctx.animate_bool_with_time(
            id.with("result-visibility"),
            ready,
            if animate { 0.15 } else { 0. },
        );
        let area = Modal::default_area(id)
            .anchor(Align2::LEFT_TOP, Vec2::ZERO)
            .default_size(screen.size())
            .fade_in(false)
            .constrain(false);
        let topmost = ctx.memory(|m| m.top_modal_layer().is_none_or(|l| l == area.layer()))
            && !egui::Popup::is_any_open(ctx);
        let escape = motion.escape.released(ctx, self.searching && topmost);
        let modal = Modal::new(id)
            .area(area)
            .frame(Frame::NONE)
            .backdrop_color(Color32::TRANSPARENT)
            .show(ctx, |ui| {
                self.search_pager.layer = Some((ctx.cumulative_pass_nr(), ui.layer_id()));
                ui.set_min_size(screen.size());
                ui.set_clip_rect(bounds.intersect(screen));
                let colors = Colors::of(ui);
                ui.painter()
                    .rect_filled(bounds, 0., colors.surface.gamma_multiply(sample.alpha));
                if !self.searching {
                    let opacity = ui.opacity();
                    ui.disable();
                    ui.set_opacity(opacity);
                }
                let back = self.searching
                    && topmost
                    && ui.input(|i| i.focused)
                    && (keyboard_back(ui)
                        || ui.input(|i| i.pointer.button_pressed(PointerButton::Extra1)));
                let main = TextStyles::of(ui).main;
                let action = main.bold();
                let cancel = action.layout_galley(ui, "Cancel", colors.primary, f32::INFINITY);
                let text_width = action
                    .single_line_width(ui, "Cancel")
                    .unwrap_or(cancel.size().x);
                let start_padding = platform_dp(ui, 4.);
                let cancel_width = text_width + start_padding + platform_dp(ui, 16.);
                let field_width =
                    (bounds.width() - 2. * MARGIN - sample.cancel * cancel_width).max(1.);
                let rect = Rect::from_min_size(
                    pos2(bounds.left() + MARGIN, top),
                    vec2(field_width, HEIGHT),
                );
                let bottom = rect.bottom() + BOTTOM;
                let band = Rect::from_min_max(
                    pos2(bounds.left(), top - padding),
                    pos2(bounds.right(), bottom),
                );
                ui.painter().rect_filled(band, 0., colors.surface);
                capsule(ui, rect, colors);
                if motion.focus_pending && !ui.is_sizing_pass() && topmost {
                    ui.memory_mut(|m| m.request_focus(edit_id));
                    motion.focus_pending = false;
                }
                let mut query = std::mem::take(&mut self.query);
                // InputField draws its label outside the fading editable
                // value. Restore it as soon as an empty search collapses.
                if !self.searching && query.is_empty() {
                    search_hint(ui, rect, colors, main);
                }
                let text_alpha = if self.searching {
                    1.
                } else {
                    // InputField waits 100ms before fading an uncleared value.
                    1. - ease(((now - motion.start) as f32 - 0.1) / 0.2, 0.4)
                };
                editor(ui, rect, edit_id, &mut query, colors, main, text_alpha);
                let button = Rect::from_center_size(
                    pos2(
                        bounds.right()
                            + cancel_width * (1. - 2. * sample.cancel)
                            + start_padding
                            + text_width / 2.,
                        rect.center().y,
                    ),
                    vec2(text_width, cancel.size().y),
                );
                if ui.is_rect_visible(button) {
                    let origin = button.min + action.galley_offset(ui, &cancel);
                    paint_galley(ui.painter(), origin, cancel, colors.primary);
                }
                let cancel =
                    ready && icon_action(ui, button, id.with("cancel"), "Cancel").clicked();
                if ready || results_alpha > 0. {
                    let area = Rect::from_min_max(
                        pos2(bounds.left(), bottom.min(bounds.bottom())),
                        bounds.max,
                    );
                    let mut results =
                        ui.new_child(UiBuilder::new().id_salt(id.with("results")).max_rect(area));
                    results.shrink_clip_rect(area);
                    results.multiply_opacity(results_alpha);
                    self.search_results(&mut results, &query, 0.);
                }
                self.query = query;
                back || cancel
            });
        if self.searching && (escape || modal.inner || modal.response.should_close()) {
            self.searching = false;
            if modal.inner {
                self.reset_query();
            }
            motion.target(false, now, animate);
            ctx.memory_mut(|m| m.surrender_focus(edit_id));
            ctx.output_mut(|o| o.ime = None);
        }
        if (motion.focus_pending && topmost) || !ready || !self.searching {
            ctx.request_repaint();
        }
        self.search_pager.motion = Some(motion);
        true
    }
}

fn search_hint(ui: &Ui, rect: Rect, colors: Colors, main: TextStyle) {
    let mut slot = rect;
    slot.min.x += platform_dp(ui, 44.);
    if !slot.is_positive() || !ui.is_rect_visible(slot) {
        return;
    }
    let style = TextStyle {
        font_size: 17.,
        ..main
    }
    .medium();
    let ink = colors.on_surface_container_high;
    let text = style.layout_galley(ui, TITLE, ink, slot.width());
    let origin =
        slot.left_center() - vec2(0., text.size().y * 0.5) + style.galley_offset(ui, &text);
    paint_galley(&ui.painter_at(slot), origin, text, ink);
}

fn capsule(ui: &Ui, rect: Rect, colors: Colors) {
    let painter = ui.painter_at(rect);
    fill_squircle(
        &painter,
        rect,
        rect.height() * 0.5,
        colors.surface_container_high,
    );
    Symbol::Search.paint(
        &painter,
        Rect::from_center_size(rect.left_center() + vec2(26., 0.), Vec2::splat(20.)),
        colors.on_surface_container_high,
    );
}

fn editor(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    query: &mut String,
    colors: Colors,
    main: TextStyle,
    alpha: f32,
) {
    let show_clear = |text: &str| !text.is_empty() && rect.width() >= 96.;
    let clear = show_clear(query);
    let visibility = ui.ctx().animate_bool_with_time(
        id.with("clear"),
        clear,
        if ui.style().animation_time > 0. {
            0.15
        } else {
            0.
        },
    );
    let mut area = rect;
    if clear || visibility > 0. {
        area.max.x -= 44.;
    }
    let mut edit = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(area)
            .layout(Layout::top_down(Align::Min)),
    );
    edit.shrink_clip_rect(area);
    edit.multiply_opacity(alpha);
    edit.visuals_mut().text_cursor.stroke.color = colors.primary;
    let response = edit.add(
        TextEdit::singleline(query)
            .id(id)
            .font(main.medium().font_id(&edit))
            .interactive(ui.is_enabled())
            .return_key(None)
            .text_color(colors.on_surface)
            .frame(false)
            .vertical_align(Align::Center)
            .desired_width(f32::INFINITY)
            .min_size(vec2(0., HEIGHT))
            .margin(Margin {
                left: 44,
                right: if clear { 0 } else { 16 },
                top: 0,
                bottom: 0,
            }),
    );
    // Filtering and editor painting already see the live text in this pass.
    // Only a clear-button visibility change needs another layout pass.
    if response.changed() && clear != show_clear(query) {
        ui.ctx().request_repaint();
    }
    if visibility > 0. {
        let target = Rect::from_center_size(
            rect.right_center() - vec2(26., 0.),
            Vec2::splat(44. * visibility),
        );
        let mut clear_ui = ui.new_child(
            UiBuilder::new()
                .id_salt(id.with("clear-button"))
                .max_rect(target),
        );
        if !clear {
            clear_ui.disable();
        }
        clear_ui.set_opacity(ui.opacity() * visibility * alpha);
        if clear_ui
            .put(
                target,
                SearchClearButton::new().content_description("Clean"),
            )
            .clicked()
        {
            query.clear();
            TextEdit::store_state(ui.ctx(), id, Default::default());
            response.request_focus();
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Key, Modifiers, Popup, RawInput};

    fn escape(pressed: bool) -> Event {
        Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn plain_search_ignores_a_popups_escape_and_a_press_from_a_detached_page() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut pages = Pages::default();
        pages.icon_options(false, false);
        pages.toggle_search();
        let frame = |pages: &mut Pages, events, popup: bool| {
            let _ = ctx.run(
                RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(420., 820.))),
                    ..Default::default()
                },
                |ctx| {
                    if popup && ctx.current_pass_index() == 0 {
                        let menu = Id::new("filter");
                        Popup::open_id(ctx, menu);
                        assert!(ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)));
                        Popup::close_id(ctx, menu);
                    }
                    pages.show_icon_search(ctx);
                },
            );
        };
        frame(&mut pages, vec![], false);
        frame(&mut pages, vec![Event::Text("Alarm".into())], false);
        frame(&mut pages, vec![escape(true)], true);
        frame(&mut pages, vec![escape(false)], false);
        assert!(pages.searching && pages.query == "Alarm");
        frame(&mut pages, vec![escape(true)], false);
        let _ = ctx.run(Default::default(), |_| {});
        frame(&mut pages, vec![escape(false)], false);
        assert!(pages.searching && pages.query == "Alarm");
        frame(&mut pages, vec![escape(true), escape(false)], false);
        assert!(!pages.searching);
    }

    #[test]
    fn the_surface_finishes_before_the_field_and_a_reversal_keeps_both_values() {
        let mut motion = Motion::default();
        motion.target(true, 0., true);
        let start = motion.sample(0., true);
        assert_eq!((start.position, start.alpha, start.cancel), (0., 0., 0.));
        let middle = motion.sample(0.1, true);
        assert!((middle.position - 0.68509).abs() < 0.0001);
        assert!((middle.alpha - 0.77556).abs() < 0.0001);
        let surface = motion.sample(0.2, true);
        assert_eq!(surface.alpha, 1.);
        assert!(surface.position < 1.);
        assert_eq!(motion.sample(0.3, true).position, 1.);
        motion.target(false, 0.2, true);
        let reversed = motion.sample(0.2, true);
        assert_eq!(surface.position, reversed.position);
        assert_eq!(surface.alpha, reversed.alpha);
        assert_eq!(surface.cancel, reversed.cancel);
        assert_eq!(motion.sample(0.5, true).position, 0.);
        motion.target(true, 0.6, false);
        let direct = motion.sample(0.6, false);
        assert_eq!((direct.position, direct.alpha, direct.cancel), (1., 1., 1.));
    }
}
