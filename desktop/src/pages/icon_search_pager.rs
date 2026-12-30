// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the Apache-2.0 component/SuperSearchBar.kt and SearchStatus.kt.

use super::{Pages, icon_action};
use egui::{
    Align, Align2, Color32, Context, Frame, Galley, Id, Layout, Margin, Modal, Rect, Sense, Ui,
    UiBuilder, Vec2, pos2, vec2,
};
use miuix::{
    Colors, SearchClearButton, Symbol,
    geometry::fill_squircle,
    input::query::{edit_query, exit_alpha, prepare_query_escape, reset_query},
    typography::{TextStyle, TextStyles, paint_galley, platform_dp, uses_platform_metrics},
};
use std::sync::Arc;

const MIN_HEIGHT: f32 = 45.;
const ICON_SLOT: f32 = 44.;
const MARGIN: f32 = 12.;
const BOTTOM: f32 = 6.;
const TITLE: &str = "Search icons";

#[derive(Clone, Copy)]
struct Viewport {
    bounds: Rect,
    inset: f32,
    header: f32,
    travel: f32,
}

impl Viewport {
    fn slot_height(self, launcher: &FieldLayout, offset: f32) -> f32 {
        // TopAppBarState reports zero collapse for a pinned wide bar. Its
        // title stays small, but IconPage retains all 12 dp above Search.
        let fraction = if self.travel > 0. {
            offset / self.travel
        } else {
            0.
        };
        launcher.dp(MARGIN * (1. - fraction)) + launcher.collapsed_height()
    }
}

#[derive(Default)]
pub(super) struct SearchPager {
    viewport: Option<Viewport>,
    search_insets: Option<(f32, f32)>,
    pub(super) result_bottom: f32,
    pub(super) layer: Option<(u64, egui::LayerId)>,
    pub(super) opaque: Option<Rect>,
    launcher: Option<FieldLayout>,
    inline_top: Option<f32>,
    padding: f32,
    motion: Option<Motion>,
}

// SearchBarFake and InputField share a minimum height, not a fixed height.
// Measure the weighted label slot once, before reserving the pinned bar.
struct FieldLayout {
    metrics: (f32, TextStyle, f32, bool),
    font: egui::FontId,
    height: f32,
    leading: f32,
    trailing: f32,
    hint: Option<(TextStyle, Arc<Galley>)>,
}

impl FieldLayout {
    fn metrics(ui: &Ui, main: TextStyle, width: f32) -> (f32, TextStyle, f32, bool) {
        (
            width,
            main,
            ui.pixels_per_point(),
            uses_platform_metrics(ui),
        )
    }

    fn measure(ui: &Ui, main: TextStyle, width: f32, clear: bool, hint: bool) -> Self {
        let slot = platform_dp(ui, ICON_SLOT).min(if clear { width * 0.5 } else { width });
        let trailing = if clear { slot } else { 0. };
        let available = width - slot - trailing;
        let style = main.medium();
        let font = style.font_id(ui);
        let mut height = platform_dp(ui, MIN_HEIGHT)
            .max(style.line_height_for(ui))
            .max(ui.fonts(|fonts| fonts.row_height(&font)));
        let hint = (hint && available > 0.).then(|| {
            let label = TextStyle {
                font_size: 17.,
                ..style
            };
            let ink = Colors::of(ui).on_surface_container_high;
            let text = label.layout_galley(ui, TITLE, ink, available);
            height = height.max(text.size().y);
            (label, text)
        });
        Self {
            metrics: Self::metrics(ui, main, width),
            font,
            height,
            leading: slot,
            trailing,
            hint,
        }
    }

    fn dp(&self, value: f32) -> f32 {
        let (_, _, scale, native) = self.metrics;
        if native {
            (value * scale).round() / scale
        } else {
            value
        }
    }

    fn collapsed_height(&self) -> f32 {
        self.height + 2. * self.dp(BOTTOM)
    }

    fn text(&self, mut rect: Rect) -> Rect {
        rect.min.x += self.leading;
        rect.max.x = (rect.max.x - self.trailing).max(rect.min.x);
        rect
    }

    // Preserve both glyphs when the cancel label leaves less than two
    // 44dp slots. Their outer and inner padding shrink in the same 16:8 ratio.
    fn icon(&self, rect: Rect, trailing: bool) -> Rect {
        let slot = if trailing {
            self.trailing
        } else {
            self.leading
        };
        let size = self.dp(20.).min(slot);
        let inset = (slot - size) * (16. / 24.) + size * 0.5;
        let center = if trailing {
            rect.right_center() - vec2(inset, 0.)
        } else {
            rect.left_center() + vec2(inset, 0.)
        };
        Rect::from_center_size(center, Vec2::splat(size))
    }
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
            alpha: blend(
                self.from.alpha,
                miuix::fast_out_slow_in((elapsed / 0.2).min(1.)),
            ),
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
        // A completed expansion must stay expanded if motion is switched
        // back on before the former 300 ms tween would have ended.
        if !animate {
            self.from = self.sample(now, false);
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
        let Some(v) = self.viewport.filter(|v| v.header > 0.) else {
            return 72.;
        };
        let launcher = self.launcher.as_ref().filter(|_| !glass);
        v.inset + 72. + launcher.map_or(0., |field| v.slot_height(field, v.travel))
    }
}

impl Pages {
    /// The top bar's minimum padding is independent of the host safe area.
    pub(crate) fn icon_search_insets(&mut self, safe_top: f32, search_top: f32, bottom: f32) {
        self.search_pager.search_insets = Some((safe_top, search_top));
        self.search_pager.result_bottom = bottom.max(0.);
    }

    pub(crate) fn icon_search_layer(&self, ctx: &Context) -> Option<egui::LayerId> {
        let (pass, layer) = self.search_pager.layer?;
        (pass == ctx.cumulative_pass_nr()).then_some(layer)
    }

    pub fn icon_viewport(&mut self, bounds: Rect, inset: f32, header: f32, travel: f32) {
        self.search_pager.viewport = Some(Viewport {
            bounds,
            inset,
            header,
            travel,
        });
    }

    /// Measured pinned search slot shared by the launcher and scrollbar.
    pub(crate) fn icon_search_rect(&self, scroll_y: f32) -> Option<Rect> {
        let v = self.search_pager.viewport?;
        if v.header <= 0. || self.glass_top {
            return None;
        }
        let offset = scroll_y.clamp(0., v.travel);
        let origin = v.bounds.min + vec2(0., v.header - offset);
        let launcher = self.search_pager.launcher.as_ref()?;
        let height = v.slot_height(launcher, offset);
        Some(Rect::from_min_size(origin, vec2(v.bounds.width(), height)))
    }

    /// Draw the regular top bar's bottom content after the scrolling page.
    pub fn icon_search_bar(&mut self, ui: &mut Ui, scroll_y: f32) {
        if let Some(rect) = self.icon_search_rect(scroll_y) {
            self.search_launcher(ui, rect);
        }
    }

    pub(super) fn reserve_icon_search_bar(&mut self, ui: &mut Ui) {
        if self.search_pager.viewport.is_some_and(|v| v.header <= 0.) {
            self.search_pager.launcher = None;
            return;
        }
        let available = self
            .search_pager
            .viewport
            .map_or_else(|| ui.available_width(), |v| v.bounds.width());
        let margin = platform_dp(ui, MARGIN);
        let width = (available - 2. * margin).max(0.);
        let main = TextStyles::of(ui).main;
        // The invisible launcher still reserves its grid space during search.
        // Reuse only its dimensions and release the hidden label's galley.
        let hidden = self.searching || self.search_pager.motion.is_some();
        let cached = self
            .search_pager
            .launcher
            .as_ref()
            .filter(|layout| hidden && layout.metrics == FieldLayout::metrics(ui, main, width));
        let collapsed = if let Some(layout) = cached {
            layout.collapsed_height()
        } else {
            let layout = FieldLayout::measure(ui, main, width, false, true);
            self.search_pager.launcher.insert(layout).collapsed_height()
        };
        let height = margin + collapsed;
        if self.search_pager.viewport.is_some() {
            ui.add_space(height);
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
        let Some(launcher) = self.search_pager.launcher.as_mut() else {
            return;
        };
        let margin = launcher.dp(MARGIN).min(outer.width() * 0.5);
        let padding = (outer.height() - launcher.collapsed_height()).clamp(0., launcher.dp(MARGIN));
        let changed = self.search_pager.padding != padding
            || self.search_pager.inline_top != Some(outer.top());
        self.search_pager.inline_top = Some(outer.top());
        self.search_pager.padding = padding;
        if self.searching || self.search_pager.motion.is_some() {
            launcher.hint = None;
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
            outer.min + vec2(margin, padding),
            vec2((outer.width() - 2. * margin).max(0.), launcher.height),
        );
        let colors = Colors::of(ui);
        ui.painter().rect_filled(outer, 0., colors.surface);
        capsule(ui, rect, colors, launcher);
        // The collapsed input is decorative. Its parent is the only tab stop.
        let launch = icon_action(ui, outer, Id::new("icon.search.launch"), TITLE);
        if launch.clicked() && self.preview.is_none() {
            launch.surrender_focus();
            self.toggle_search();
            ui.ctx().request_repaint();
        }
    }

    pub(super) fn plain_search(&mut self, ctx: &Context, resuming: bool) -> bool {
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
            reset_query(ctx, edit_id);
        }
        motion.target(self.searching, now, animate);
        motion.focus_pending |= resuming;
        let sample = motion.sample(now, animate);
        if !self.searching && sample.position <= 0. {
            self.search_pager.motion = None;
            ctx.memory_mut(|m| m.surrender_focus(edit_id));
            reset_query(ctx, edit_id);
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
        let active = self.searching && topmost;
        if active {
            prepare_query_escape(ctx, edit_id);
        }
        let escape = motion.escape.released(ctx, active);
        let back = active && miuix::SearchEscape::consume_system_back(ctx);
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
                if !active {
                    motion.focus_pending |= self.searching && ui.memory(|m| m.has_focus(edit_id));
                    let opacity = ui.opacity();
                    ui.disable();
                    ui.set_opacity(opacity);
                }
                let main = TextStyles::of(ui).main;
                let action = main.bold();
                // SuperSearchBar measures Cancel first and gives the rest to
                // the padded input. Neither child gets an unbounded width.
                let start_padding = platform_dp(ui, 4.).min(bounds.width());
                let end_padding = platform_dp(ui, 16.).min(bounds.width() - start_padding);
                let available = (bounds.width() - start_padding - end_padding).max(0.);
                let cancel = action.layout_galley(ui, "Cancel", colors.primary, available);
                let text_width = if cancel.rows.len() == 1 {
                    action
                        .single_line_width(ui, "Cancel")
                        .unwrap_or(cancel.size().x)
                } else {
                    cancel.size().x
                }
                .min(available);
                let cancel_width = text_width + start_padding + end_padding;
                let remaining = (bounds.width() - sample.cancel * cancel_width).max(0.);
                let margin = platform_dp(ui, MARGIN).min(remaining * 0.5);
                let field_width = remaining - 2. * margin;
                let mut query = std::mem::take(&mut self.query);
                // SuperSearchBar delegates to the same InputField as Home.
                // Its inner text finishes before the 300 ms pager exit.
                let text_alpha = if self.searching {
                    1.
                } else {
                    exit_alpha(now - motion.start, animate)
                };
                if text_alpha == 0. && !query.is_empty() {
                    query.clear();
                    reset_query(ctx, edit_id);
                }
                let visibility = ctx.animate_bool_with_time(
                    edit_id.with("clear"),
                    !query.is_empty(),
                    if animate { 0.15 } else { 0. },
                );
                let mut field = FieldLayout::measure(
                    ui,
                    main,
                    field_width,
                    !query.is_empty() || visibility > 0.,
                    !self.searching && query.is_empty(),
                );
                let row_height = field.height.max(cancel.size().y);
                let top = bounds.top() + field.dp(top - bounds.top());
                let rect = Rect::from_min_size(
                    pos2(
                        bounds.left() + margin,
                        top + (row_height - field.height) * 0.5,
                    ),
                    vec2(field_width, field.height),
                );
                let bottom = top + row_height + field.dp(BOTTOM);
                let band = Rect::from_min_max(
                    pos2(bounds.left(), top - padding),
                    pos2(bounds.right(), bottom),
                );
                ui.painter().rect_filled(band, 0., colors.surface);
                capsule(ui, rect, colors, &mut field);
                if motion.focus_pending && !ui.is_sizing_pass() && topmost {
                    ui.memory_mut(|m| m.request_focus(edit_id));
                    motion.focus_pending = false;
                }
                editor(
                    ui, rect, edit_id, &mut query, &field, visibility, text_alpha,
                );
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
                if button.is_positive() && ui.is_rect_visible(button) {
                    let origin = button.min + action.galley_offset(ui, &cancel);
                    paint_galley(ui.painter(), origin, cancel, colors.primary);
                }
                let cancel = ready
                    && button.is_positive()
                    && icon_action(ui, button, id.with("cancel"), "Cancel").clicked();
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

fn capsule(ui: &Ui, rect: Rect, colors: Colors, layout: &mut FieldLayout) {
    if !rect.is_positive() || !ui.is_rect_visible(rect) {
        return;
    }
    let painter = ui.painter_at(rect);
    fill_squircle(
        &painter,
        rect,
        rect.height() * 0.5,
        colors.surface_container_high,
    );
    let ink = colors.on_surface_container_high;
    Symbol::Search.paint(&painter, layout.icon(rect, false), ink);
    // Restore the label independently of the editable value's exit fade.
    if let Some((style, text)) = layout.hint.take() {
        let slot = layout.text(rect);
        let origin =
            slot.left_center() - vec2(0., text.size().y * 0.5) + style.galley_offset(ui, &text);
        paint_galley(&ui.painter_at(slot), origin, text, ink);
    }
}

fn editor(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    query: &mut String,
    layout: &FieldLayout,
    visibility: f32,
    alpha: f32,
) {
    let colors = Colors::of(ui);
    let was_empty = query.is_empty();
    let pad = ui.interact(
        rect,
        id.with("pad"),
        Sense::click() - Sense::focusable_noninteractive(),
    );
    // The lens and padding belong to InputField. On a completed tap,
    // restore focus before TextEdit consumes the release's input batch.
    if ui.is_enabled() && pad.clicked() {
        ui.memory_mut(|m| m.request_focus(id));
    }
    let mut edit = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
    );
    // TextEdit enforces a minimum line width. Keep its paint and hit target
    // inside the flexible slot even when the two icons consume all the space.
    edit.shrink_clip_rect(layout.text(rect).expand(1.).intersect(rect));
    edit.multiply_opacity(alpha);
    edit.visuals_mut().text_cursor.stroke.color = colors.primary;
    // SuperSearchBar's onSearch is empty. Enter submits without dismissal.
    let (response, _, _) = edit_query(
        &mut edit,
        id,
        query,
        ui.is_enabled(),
        Margin {
            left: layout.leading.round() as i8,
            right: layout.trailing.round() as i8,
            top: 0,
            bottom: 0,
        },
        layout.font.clone(),
        |editor| {
            editor
                .text_color(colors.on_surface)
                .vertical_align(Align::Center)
                .min_size(vec2(0., rect.height()))
        },
    );
    // TextEdit keeps logical focus while the window is inactive. Withhold
    // its keyboard rectangle until this window is active again.
    if ui.is_enabled() && !ui.input(|i| i.focused) && ui.memory(|m| m.has_focus(id)) {
        ui.output_mut(|o| o.ime = None);
    }
    if visibility > 0. && layout.trailing > 0. {
        let icon = layout.icon(rect, true);
        let target = Rect::from_center_size(
            icon.center(),
            vec2(icon.width(), layout.dp(ICON_SLOT).min(rect.height())) * visibility,
        );
        let mut clear_ui = ui.new_child(
            UiBuilder::new()
                .id_salt(id.with("clear-button"))
                .max_rect(target),
        );
        if query.is_empty() {
            clear_ui.disable();
        }
        clear_ui.set_opacity(ui.opacity() * visibility);
        if clear_ui
            .put(
                target,
                SearchClearButton::new().content_description("Clean"),
            )
            .clicked()
        {
            query.clear();
            reset_query(ui.ctx(), id);
            response.request_focus();
        }
    }
    // The first commit needs the trailing slot. A Clear click happens after
    // TextEdit painted the old line and published the previous IME position.
    if was_empty != query.is_empty() {
        ui.ctx()
            .request_discard("Synchronize icon search text, clear button and IME");
        if ui.ctx().will_discard() {
            // Shift+Tab can move focus to Cancel at the start of the retry.
            // PlatformOutput::append otherwise retains this pass's IME rect
            // when the final pass has no editor to replace it.
            ui.output_mut(|o| o.ime = None);
        } else {
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, ImeEvent, Key, Modifiers, PointerButton, Popup, RawInput, Shape};

    fn desktop_context() -> Context {
        let ctx = Context::default();
        // Desktop metrics also require the regular Miuix family. Register the
        // bundled egui stack so this test never depends on an installed MiSans.
        let mut fonts = egui::FontDefinitions::default();
        let stack = fonts.families[&egui::FontFamily::Proportional].clone();
        fonts
            .families
            .insert(miuix::typography::FontWeight::Normal.family(), stack);
        ctx.set_fonts(fonts);
        miuix::typography::set_platform_metrics(&ctx, true);
        ctx
    }

    fn scaled_input(width: f32, events: Vec<Event>) -> RawInput {
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 640.))),
            events,
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(1.75);
        input
    }

    #[test]
    fn narrow_input_keeps_clear_separate_from_cancel_and_restores_focus() {
        let ctx = desktop_context();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut pages = Pages::default();
        pages.icon_options(false, false);
        pages.toggle_search();
        pages.query.push_str("Search");
        let frame = |pages: &mut Pages, width, events| {
            let _ = ctx.run(scaled_input(width, events), |ctx| {
                pages.show_icon_search(ctx);
            });
        };
        let pager = Id::new("icon.search.pager");
        let editor = pager.with("query");
        frame(&mut pages, 380., vec![]);
        frame(&mut pages, 380., vec![]);
        let cancel_width = ctx
            .read_response(pager.with("cancel"))
            .unwrap()
            .rect
            .width();
        let width = 92. + 2. * MARGIN + 4. + cancel_width + 16.;
        frame(&mut pages, width, vec![]);
        let field = ctx.read_response(editor.with("pad")).unwrap().rect;
        assert!((field.width() - 92.).abs() < 0.01);
        assert!(field.right() < ctx.read_response(pager.with("cancel")).unwrap().rect.left());
        let pos = field.right_center() - vec2(26., 0.);
        frame(&mut pages, width, vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(
                &mut pages,
                width,
                vec![Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                }],
            );
        }
        assert!(pages.query.is_empty() && pages.searching);
        assert!(ctx.memory(|m| m.has_focus(editor)));
    }

    #[test]
    fn plain_search_updates_the_ime_on_commit_and_clear_without_a_stale_frame() {
        let ctx = desktop_context();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut pages = Pages::default();
        pages.icon_options(false, false);
        pages.toggle_search();
        let editor = Id::new("icon.search.pager").with("query");
        let frame = |pages: &mut Pages, events| {
            ctx.run(scaled_input(380., events), |ctx| {
                pages.show_icon_search(ctx);
            })
        };
        frame(&mut pages, vec![]);
        let empty = frame(&mut pages, vec![]).platform_output.ime.unwrap();
        let query = "中文".repeat(24);
        frame(
            &mut pages,
            vec![Event::Ime(ImeEvent::Preedit("zhong".into()))],
        );
        let committed = frame(
            &mut pages,
            vec![
                Event::Ime(ImeEvent::Commit(query.clone())),
                Event::Ime(ImeEvent::Disabled),
            ],
        );
        let settled = frame(&mut pages, vec![]);
        assert_eq!(pages.query, query);
        assert_eq!(
            committed.platform_output.ime.unwrap(),
            settled.platform_output.ime.unwrap()
        );
        assert_eq!(settled.platform_output.num_completed_passes, 1);

        let field = ctx.read_response(editor.with("pad")).unwrap().rect;
        let pos = field.right_center() - vec2(26., 0.);
        let pointer = |pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        frame(&mut pages, vec![Event::PointerMoved(pos), pointer(true)]);
        let cleared = frame(&mut pages, vec![pointer(false)]);
        assert!(pages.searching && pages.query.is_empty() && pages.last_query.is_empty());
        assert!(ctx.memory(|m| m.has_focus(editor)));
        assert_eq!(cleared.platform_output.ime, Some(empty));
        assert!(!cleared.shapes.iter().any(|s| matches!(&s.shape,
            Shape::Text(t) if t.galley.text() == query
        )));
        frame(&mut pages, vec![Event::Text("Alarm".into())]);
        assert_eq!(pages.matches.first(), Some(&Symbol::Alarm));
    }

    #[test]
    fn shift_tab_on_first_text_does_not_forward_the_discarded_ime_to_cancel() {
        let ctx = desktop_context();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut pages = Pages::default();
        pages.icon_options(false, false);
        pages.toggle_search();
        let frame = |pages: &mut Pages, events| {
            ctx.run(scaled_input(380., events), |ctx| {
                pages.show_icon_search(ctx);
            })
        };
        frame(&mut pages, vec![]);
        assert!(frame(&mut pages, vec![]).platform_output.ime.is_some());
        // Ordinary text and a keyboard focus transfer can share one host
        // batch. egui applies backwards traversal on the following pass.
        let tab = |pressed| Event::Key {
            key: Key::Tab,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::SHIFT,
        };
        let out = frame(
            &mut pages,
            vec![Event::Text("S".into()), tab(true), tab(false)],
        );
        assert_eq!(out.platform_output.num_completed_passes, 2);
        assert!(pages.searching && pages.query == "S" && pages.last_query == "S");
        assert!(ctx.memory(|m| m.has_focus(Id::new("icon.search.pager").with("cancel"))));
        assert!(out.platform_output.ime.is_none());
    }

    #[test]
    fn plain_search_accepts_the_lens_release_batch_and_suspends_inactive_ime() {
        for edit in [
            Event::Text("Alarm".into()),
            Event::Paste("Alarm".into()),
            Event::Ime(ImeEvent::Commit("Alarm".into())),
        ] {
            let ctx = desktop_context();
            ctx.style_mut(|s| s.animation_time = 0.);
            let mut pages = Pages::default();
            pages.icon_options(false, false);
            pages.toggle_search();
            let frame = |pages: &mut Pages, focused, events| {
                let mut input = scaled_input(380., events);
                input.focused = focused;
                ctx.run(input, |ctx| {
                    pages.show_icon_search(ctx);
                })
            };
            let pager = Id::new("icon.search.pager");
            let editor = pager.with("query");
            let _ = frame(&mut pages, true, vec![]);
            let _ = frame(&mut pages, true, vec![]);
            let pad = ctx.read_response(editor.with("pad")).unwrap();
            let pos = pad.rect.left_center() + vec2(26., 0.);
            ctx.read_response(pager.with("cancel"))
                .unwrap()
                .request_focus();
            let pointer = |pressed| Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: Modifiers::NONE,
            };
            let _ = frame(
                &mut pages,
                true,
                vec![Event::PointerMoved(pos), pointer(true)],
            );
            assert!(!ctx.memory(|m| m.has_focus(editor)));
            let out = frame(&mut pages, true, vec![pointer(false), edit]);
            assert_eq!(pages.query, "Alarm");
            assert!(ctx.memory(|m| m.has_focus(editor)) && out.platform_output.ime.is_some());
            for focused in [false, true] {
                let out = frame(&mut pages, focused, vec![Event::WindowFocused(focused)]);
                assert_eq!(out.platform_output.ime.is_some(), focused);
                assert!(ctx.memory(|m| m.has_focus(editor)) && pages.searching);
                assert_eq!(pages.query, "Alarm");
            }
        }
    }

    #[test]
    fn pinned_slot_remeasures_the_hidden_launcher_for_larger_text() {
        let ctx = desktop_context();
        let mut pages = Pages::default();
        pages.icon_options(false, false);
        pages.toggle_search();
        let mut draw = |main| {
            TextStyles {
                main,
                ..Default::default()
            }
            .apply(&ctx);
            let _ = ctx.run(scaled_input(380., vec![]), |ctx| {
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| {
                        assert_eq!(ui.pixels_per_point(), 1.75);
                        assert!(uses_platform_metrics(ui));
                        pages.icon_viewport(ui.max_rect(), 16., 108., 36.);
                        pages.reserve_icon_search_bar(ui);
                        pages.icon_search_bar(ui, 100.);
                    });
            });
            let slot = pages.icon_search_rect(100.).unwrap();
            assert!(
                (pages.search_pager.grid_clearance(false) - 16. - 72. - slot.height()).abs()
                    < 0.001
            );
            let bounds = pages.search_pager.viewport.unwrap().bounds;
            pages.icon_viewport(bounds, 16., 72., 0.);
            let pinned = pages.icon_search_rect(100.).unwrap();
            assert_eq!(pages.icon_search_rect(0.), Some(pinned));
            assert_eq!(((pinned.height() - slot.height()) * 1.75).round(), 21.);
            assert!(
                (pages.search_pager.grid_clearance(false) - 88. - pinned.height()).abs() < 0.001
            );
            slot.height()
        };
        let normal = draw(TextStyles::default().main);
        assert_eq!((normal * 1.75).round(), 79. + 2. * 11.);
        let large = draw(TextStyle::new(48.).line_height(1.5));
        assert!(large >= 72. + 2. * BOTTOM);
        assert_eq!(draw(TextStyles::default().main), normal);
    }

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
    fn plain_search_filters_commits_and_escape_first_cancels_a_candidate() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut pages = Pages::default();
        pages.icon_options(false, false);
        pages.toggle_search();
        let frame = |pages: &mut Pages, events| {
            ctx.run(scaled_input(380., events), |ctx| {
                pages.show_icon_search(ctx);
            })
        };
        frame(&mut pages, vec![]);
        frame(&mut pages, vec![]);
        frame(&mut pages, vec![Event::Text("Search".into())]);
        let previous = pages.matches.clone();
        assert_eq!(previous.first(), Some(&Symbol::Search));
        let composing = frame(
            &mut pages,
            vec![
                Event::Ime(ImeEvent::Enabled),
                Event::Ime(ImeEvent::Preedit("ni".into())),
            ],
        );
        assert!(
            composing
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.job.text == "Searchni"))
        );
        assert_eq!(pages.query, "Search");
        assert_eq!(pages.last_query, "Search");
        assert_eq!(pages.matches, previous);
        frame(&mut pages, vec![escape(true)]);
        frame(&mut pages, vec![escape(false)]);
        assert!(
            pages.searching
                && ctx.memory(|m| m.has_focus(Id::new("icon.search.pager").with("query")))
        );
        frame(
            &mut pages,
            vec![Event::Ime(ImeEvent::Commit("你\n好".into()))],
        );
        assert_eq!(pages.query, "Search你 好");
        assert_eq!(pages.last_query, pages.query);
        frame(&mut pages, vec![escape(true), escape(false)]);
        assert!(!pages.searching);
    }

    #[test]
    fn plain_search_fades_only_the_editor_and_restores_the_label_before_exit() {
        let ctx = Context::default();
        let mut pages = Pages::default();
        pages.icon_options(false, false);
        pages.toggle_search();
        pages.query.push_str("NoMatchingIcon");
        let current_field = std::cell::Cell::new(Rect::NOTHING);
        let frame = |pages: &mut Pages, time, events| {
            ctx.run(
                RawInput {
                    time: Some(time),
                    ..scaled_input(380., events)
                },
                |ctx| {
                    pages.show_icon_search(ctx);
                    // The input widens while Cancel slides out. Inspect its
                    // bounds during the same pass that recorded the icon.
                    let pad = Id::new("icon.search.pager").with("query").with("pad");
                    current_field.set(ctx.read_response(pad).unwrap().rect);
                },
            )
        };
        let clear_ink = |out: &egui::FullOutput| {
            let field = current_field.get();
            out.shapes
                .iter()
                .find_map(|s| {
                    let Shape::Mesh(m) = &s.shape else {
                        return None;
                    };
                    let bounds = m.calc_bounds();
                    (field.contains(bounds.center()) && bounds.left() > field.center().x)
                        .then(|| m.vertices[0].color)
                })
                .unwrap()
        };
        frame(&mut pages, 0., vec![]);
        frame(&mut pages, 0.4, vec![]);
        let text_ink = |out: &egui::FullOutput| {
            out.shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(t) if t.galley.job.text == "NoMatchingIcon" => Some(
                        t.override_text_color
                            .unwrap_or(t.fallback_color)
                            .gamma_multiply(t.opacity_factor)
                            .a(),
                    ),
                    _ => None,
                })
                .unwrap()
        };
        let initial = frame(&mut pages, 0.6, vec![]);
        let clear = clear_ink(&initial);
        frame(&mut pages, 1., vec![escape(true), escape(false)]);
        let fading = frame(&mut pages, 1.19, vec![]);
        assert_eq!(clear_ink(&fading), clear);
        assert!(text_ink(&fading) > 0 && text_ink(&fading) < text_ink(&initial));
        let restored = frame(&mut pages, 1.28, vec![]);
        assert!(pages.query.is_empty() && pages.search_pager.motion.is_some());
        assert!(
            restored
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.job.text == TITLE))
        );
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
    fn covering_menu_owns_text_and_held_back_cannot_close_the_revealed_search() {
        for glass in [false, true] {
            let ctx = Context::default();
            ctx.style_mut(|s| s.animation_time = 0.);
            let mut pages = Pages::default();
            pages.icon_options(glass, false);
            pages.toggle_search();
            let menu = Id::new("search-filter");
            let frame = |pages: &mut Pages, events, covered| {
                let _ = ctx.run(scaled_input(380., events), |ctx| {
                    if covered {
                        Popup::open_id(ctx, menu);
                    } else {
                        Popup::close_id(ctx, menu);
                    }
                    pages.show_icon_search(ctx);
                });
            };
            let back = |pressed| Event::Key {
                key: Key::BrowserBack,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            };
            frame(&mut pages, vec![], false);
            frame(&mut pages, vec![], false);
            frame(&mut pages, vec![Event::Text("Alarm".into())], false);
            frame(
                &mut pages,
                vec![Event::Text("menu".into()), back(true)],
                true,
            );
            assert!(pages.searching && pages.query == "Alarm");
            // egui derives repeat from the key that is still down.
            frame(&mut pages, vec![back(true)], false);
            assert!(pages.searching && pages.query == "Alarm");
            frame(
                &mut pages,
                vec![back(false), Event::Text("s".into())],
                false,
            );
            assert_eq!(pages.query, "Alarms");
            frame(&mut pages, vec![back(true)], false);
            assert!(!pages.searching && pages.query.is_empty());
        }
    }

    #[test]
    fn mouse_back_already_consumed_by_the_route_cannot_also_close_the_pager() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut pages = Pages::default();
        pages.icon_options(false, false);
        pages.toggle_search();
        let tap = || {
            [true, false]
                .map(|pressed| Event::PointerButton {
                    pos: pos2(80., 150.),
                    button: PointerButton::Extra1,
                    pressed,
                    modifiers: Modifiers::NONE,
                })
                .to_vec()
        };
        let frame = |pages: &mut Pages, events, consumed| {
            let _ = ctx.run(scaled_input(380., events), |ctx| {
                if consumed && ctx.current_pass_index() == 0 {
                    assert!(miuix::SearchEscape::consume_system_back(ctx));
                }
                pages.show_icon_search(ctx);
            });
        };
        frame(&mut pages, vec![], false);
        frame(&mut pages, vec![], false);
        frame(&mut pages, tap(), true);
        assert!(pages.searching);
        frame(&mut pages, tap(), false);
        assert!(!pages.searching);
    }

    #[test]
    fn enabling_motion_does_not_replay_an_already_completed_search_entry() {
        for animated_entry in [false, true] {
            let mut motion = Motion::default();
            motion.target(true, 0., animated_entry);
            motion.target(true, 0.05, false);
            motion.target(true, 0.06, true);
            let shown = motion.sample(0.06, true);
            assert_eq!((shown.position, shown.alpha, shown.cancel), (1., 1., 1.));
            motion.target(false, 0.07, true);
            assert_eq!(motion.sample(0.07, true).position, 1.);
            assert_eq!(motion.sample(0.38, true).position, 0.);
        }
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
        assert_eq!(middle.alpha, miuix::fast_out_slow_in(0.5));
        let surface = motion.sample(0.2, true);
        assert_eq!(surface.alpha, 1.);
        assert!(surface.position < 1.);
        assert_eq!(motion.sample(0.3, true).position, 1.);
        assert_eq!(motion.sample(0.3, true).alpha, 1.);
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
