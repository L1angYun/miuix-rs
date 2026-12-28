// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Apache-2.0 GlassSearchOverlay.kt and SearchClearButton.kt.

//! Full-screen search with a glass input, animated cancellation and a scrolling header.

use crate::{
    Colors, GlassSurface, SearchClearButton, Symbol,
    geometry::fill_squircle,
    glass_popup::GlassPopupFilter,
    input::transform::{cancel_query_escape, edit_query, reset_query},
    typography::TextStyles,
};
use egui::{
    Align, Align2, Color32, Context, CursorIcon, Event, Frame, Id, Key, Layout, Margin, Mesh,
    Modal, Modifiers, PointerButton, Popup, Rect, Response, RichText, Sense, TextureId, Ui,
    UiBuilder, Vec2, WidgetInfo, WidgetType, pos2, vec2,
};
use std::{hash::Hash, sync::Arc};

pub(crate) mod hint;

/// Pairs Escape presses with releases for a single search overlay.
///
/// Store one per overlay and reset it when expansion changes. A higher layer
/// may consume the press and disappear before the release reaches this layer.
#[derive(Clone, Copy, Default)]
pub struct SearchEscape {
    held_frame: Option<u64>,
}

impl SearchEscape {
    /// Call each frame with `active` true only for the expanded, topmost
    /// search without an open popup. An interrupted gesture is discarded.
    /// System Back is handled independently on press.
    pub fn released(&mut self, ctx: &Context, active: bool) -> bool {
        let frame = ctx.cumulative_frame_nr();
        let mut held = self
            .held_frame
            .take()
            .is_some_and(|last| frame.wrapping_sub(last) <= 1);
        if !active {
            return false;
        }
        ctx.input_mut(|input| {
            if !input.focused {
                return false;
            }
            let mut focused = true;
            let mut released = false;
            // Only unconsumed events belong to this overlay. Preserve order
            // even when an old release and a fresh press arrive together.
            input.events.retain(|event| match *event {
                Event::WindowFocused(value) => {
                    focused = value;
                    held &= focused;
                    true
                }
                Event::Key {
                    key: Key::Escape,
                    pressed: true,
                    repeat,
                    ..
                } if focused => {
                    held |= !repeat;
                    !held
                }
                Event::Key {
                    key: Key::Escape,
                    pressed: false,
                    ..
                } if held => {
                    held = false;
                    released = true;
                    false
                }
                _ => true,
            });
            // A different consumer may already have taken the matching release.
            if held && !released && input.key_down(Key::Escape) {
                self.held_frame = Some(frame);
            }
            released
        })
    }
}

#[derive(Clone, Copy, Default)]
struct Sample {
    progress: f32,
    cancel: f32,
    page_fade: f32,
    blur: f32,
}

#[derive(Clone, Copy)]
struct HeaderFade {
    from: f32,
    to: f32,
    start: f64,
}

impl HeaderFade {
    // A short scroll can reverse the fade before it settles. Both directions
    // use the full tween duration from the current, possibly partial, alpha.
    fn update(
        slot: &mut Option<Self>,
        visible: bool,
        now: f64,
        duration: f64,
        animate: bool,
    ) -> f32 {
        let target = f32::from(visible);
        let initial = Self {
            from: target,
            to: target,
            start: now,
        };
        let fade = slot.get_or_insert(initial);
        if !animate {
            *fade = initial;
        }
        let t = ((now - fade.start) / duration).clamp(0., 1.) as f32;
        let value = egui::lerp(fade.from..=fade.to, t);
        if fade.to != target {
            *fade = Self {
                from: value,
                ..initial
            };
        }
        value
    }
}

#[derive(Clone, Copy, Default)]
struct Transition {
    frame: u64,
    from: Sample,
    expanded: bool,
    start: f64,
    focus_pending: bool,
    ime_hidden: bool,
    ime: Option<egui::output::IMEOutput>,
    escape: SearchEscape,
    band: Option<HeaderFade>,
    material: Option<HeaderFade>,
}

// One second of the upstream damped oscillator played over 400ms.
fn geometry(t: f32) -> f32 {
    if t >= 1. {
        return 1.;
    }
    let omega = std::f32::consts::TAU / 0.75;
    let decay = -0.98 * omega;
    let frequency = (omega * omega - decay * decay).sqrt();
    let (s, c) = (frequency * t).sin_cos();
    1. + (decay * t).exp() * (decay / frequency * s - c)
}

fn page_easing(t: f32, opening: bool) -> f32 {
    if t <= 0. || t >= 1. {
        return t;
    }
    let (x1, x2, y2) = if opening {
        (0., 0.67, 1.)
    } else {
        (0.26, 0.6, 0.2)
    };
    let cubic = |u: f32, a: f32, b: f32| {
        let v = 1. - u;
        3. * u * v * (v * a + u * b) + u * u * u
    };
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..15 {
        let mid = (lo + hi) / 2.;
        if cubic(mid, x1, x2) < t {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    cubic((lo + hi) / 2., 0., y2)
}

impl Transition {
    fn sample(self, now: f64, animate: bool) -> Sample {
        let time = if animate {
            (now - self.start).max(0.) as f32
        } else {
            1.
        };
        let blend = |from, progress| egui::lerp(from..=f32::from(self.expanded), progress);
        let delay = if self.expanded { 0.1 } else { 0. };
        Sample {
            progress: blend(self.from.progress, geometry(time / 0.4)),
            cancel: blend(self.from.cancel, ((time - delay) / 0.15).clamp(0., 1.)),
            page_fade: blend(
                self.from.page_fade,
                page_easing((time / 0.15).min(1.), self.expanded),
            ),
            blur: blend(
                self.from.blur,
                (time / if self.expanded { 0.15 } else { 0.12 }).min(1.),
            ),
        }
    }

    fn switch(&mut self, expanded: bool, now: f64, animate: bool) {
        self.from = self.sample(now, animate);
        self.expanded = expanded;
        self.start = now;
        self.focus_pending = expanded;
        self.ime_hidden = !expanded;
        self.ime = None;
        self.escape = SearchEscape::default();
    }
}

/// Result from a visible search overlay, including its exit animation.
pub struct GlassSearchResponse<R> {
    /// Return value of the results callback.
    pub inner: R,
    /// The editor keeps its native focus and change notifications.
    pub field: Response,
    pub clear: Option<Response>,
    pub cancel: Response,
    /// Enter or the keyboard's Done action hid the keyboard and kept the results visible.
    pub submitted: bool,
    /// Geometry and content opacity, from fully hidden to fully shown.
    pub progress: f32,
}

/// A full-screen modal search layer. Use a stable ID and call [`Self::show`]
/// every frame, including while closed, so the exit can finish.
///
/// Results receive the full content area under the header. Reserve
/// [`Self::content_top`] inside the scrolling content and pass back its
/// scroll distance using [`Self::scroll_offset`].
#[must_use = "Call show to paint the search overlay"]
pub struct GlassSearchOverlay<'a> {
    id: Id,
    label: &'a str,
    top: f32,
    padding: f32,
    sides: Vec2,
    ime: f32,
    offset: f32,
    threshold: Option<f32>,
    backdrop: Option<TextureId>,
    progressive: Option<TextureId>,
    capture: Option<fn(&Ui, TextureId) -> egui::PaintCallback>,
    foreground: Option<TextureId>,
    filter: Option<GlassPopupFilter>,
    blur: bool,
    stroke: bool,
    shadow: bool,
    rtl: bool,
    search_icon: Symbol,
    close_icon: Symbol,
}

impl<'a> GlassSearchOverlay<'a> {
    pub const BAR_HEIGHT: f32 = 44.;
    pub const HORIZONTAL_PADDING: f32 = crate::GlassTopAppBar::HORIZONTAL_PADDING;
    pub const VERTICAL_PADDING: f32 = 4.;
    pub const PROGRESSIVE_BLUR_OVERHANG: f32 = crate::GlassTopAppBar::PROGRESSIVE_BLUR_OVERHANG;
    pub const PROGRESSIVE_BLUR_RADIUS: f32 = crate::GlassTopAppBar::PROGRESSIVE_BLUR_RADIUS;

    pub fn new(id: impl Hash) -> Self {
        Self {
            id: Id::new(("miuix_search", id)),
            label: "Search",
            top: 0.,
            padding: 0.,
            sides: Vec2::ZERO,
            ime: 0.,
            offset: 0.,
            threshold: None,
            backdrop: None,
            progressive: None,
            capture: None,
            foreground: None,
            filter: None,
            blur: true,
            stroke: true,
            shadow: true,
            rtl: false,
            search_icon: Symbol::Search,
            close_icon: Symbol::Close1,
        }
    }

    pub fn label(mut self, label: &'a str) -> Self {
        self.label = label;
        self
    }

    /// Safe area above the search field, in logical points.
    pub fn top_inset(mut self, top: f32) -> Self {
        self.top = top.max(0.);
        self
    }

    /// Extra clearance below a floating rail or another fixed header.
    pub fn search_top_padding(mut self, padding: f32) -> Self {
        self.padding = padding.max(0.);
        self
    }

    pub fn horizontal_insets(mut self, left: f32, right: f32) -> Self {
        self.sides = vec2(left.max(0.), right.max(0.));
        self
    }

    /// Set this when the host's screen rectangle includes the software keyboard.
    pub fn ime_inset(mut self, bottom: f32) -> Self {
        self.ime = bottom.max(0.);
        self
    }

    pub fn content_top(&self) -> f32 {
        self.top + self.padding + Self::BAR_HEIGHT + 2. * Self::VERTICAL_PADDING
    }

    pub fn scroll_offset(mut self, points: f32) -> Self {
        self.offset = points.max(0.);
        self
    }

    /// Keep both pills solid up to this scroll distance. Omit for permanent glass.
    pub fn scroll_material_threshold(mut self, points: f32) -> Self {
        self.threshold = Some(points.max(0.));
        self
    }

    /// Screen-space glass texture captured after painting the results.
    pub fn backdrop_texture(mut self, id: TextureId) -> Self {
        self.backdrop = Some(id);
        self
    }

    /// Optional top-to-bottom progressive blur of the result list. Use the
    /// same gradient and [Self::PROGRESSIVE_BLUR_RADIUS] as the top app bar.
    pub fn progressive_texture(mut self, id: TextureId) -> Self {
        self.progressive = Some(id);
        self
    }

    /// Emit a renderer marker immediately before the active header texture.
    /// The supplied UI spans the results viewport, excluding the keyboard.
    /// The texture mesh itself covers only the band and its overhang.
    pub fn progressive_capture(
        mut self,
        capture: fn(&Ui, TextureId) -> egui::PaintCallback,
    ) -> Self {
        self.capture = Some(capture);
        self
    }

    /// Optional foreground blur for the moving cancel button.
    pub fn foreground_texture(mut self, id: TextureId) -> Self {
        self.foreground = Some(id);
        self
    }

    /// Composite the complete Cancel button at its animated opacity and
    /// physical blur radius. Takes precedence over [Self::foreground_texture].
    pub fn foreground_filter(mut self, filter: GlassPopupFilter) -> Self {
        self.filter = Some(filter);
        self
    }

    pub fn blur_enabled(mut self, enabled: bool) -> Self {
        self.blur = enabled;
        self
    }

    pub fn stroke(mut self, enabled: bool) -> Self {
        self.stroke = enabled;
        self
    }

    pub fn shadow(mut self, enabled: bool) -> Self {
        self.shadow = enabled;
        self
    }

    pub fn right_to_left(mut self, enabled: bool) -> Self {
        self.rtl = enabled;
        self
    }

    pub fn search_icon(mut self, icon: Symbol) -> Self {
        self.search_icon = icon;
        self
    }

    pub fn close_icon(mut self, icon: Symbol) -> Self {
        self.close_icon = icon;
        self
    }

    fn release_focus(&self, ctx: &Context) {
        let Some(id) = ctx.memory(|m| m.focused()) else {
            return;
        };
        // Tab can put focus on either action or inside a result. Leave
        // unrelated layers (such as another modal) untouched on dismissal.
        if id == self.id.with("query")
            || id == self.id.with("cancel")
            || id == self.id.with("clear")
            || ctx
                .read_response(id)
                .is_some_and(|r| r.layer_id == Modal::default_area(self.id).layer())
        {
            ctx.memory_mut(|m| m.surrender_focus(id));
            ctx.output_mut(|o| o.ime = None);
        }
    }

    // Leaving composition (for example when switching to a regular search
    // bar) disposes the overlay. A second layout pass is still the same frame.
    fn transition(&self, ctx: &Context) -> Option<Transition> {
        let state = ctx.data(|d| d.get_temp::<Transition>(self.id))?;
        if ctx.cumulative_frame_nr().wrapping_sub(state.frame) <= 1 {
            return Some(state);
        }
        let editor = self.id.with("query");
        ctx.data_mut(|d| d.remove::<Transition>(self.id));
        self.release_focus(ctx);
        reset_query(ctx, editor);
        None
    }

    /// Sample the underlying page opacity, top-bar scale and normalized
    /// top-bar blur strength before painting the page.
    pub fn page_transition(&self, ctx: &Context) -> (f32, f32, f32) {
        let Some(state) = self.transition(ctx) else {
            return (1., 1., 0.);
        };
        let sample = state.sample(ctx.input(|i| i.time), ctx.style().animation_time > 0.);
        (
            1. - sample.page_fade,
            1. - 0.1 * sample.progress,
            if self.blur { sample.blur } else { 0. },
        )
    }

    fn rectangles(&self, screen: Rect, progress: f32, density: f32) -> (Rect, Rect) {
        let dp = |x: f32| (x * density).round() / density;
        let left =
            (screen.left() + dp(self.sides.x) + dp(Self::HORIZONTAL_PADDING)).min(screen.right());
        let right = (screen.right() - dp(self.sides.y) - dp(Self::HORIZONTAL_PADDING)).max(left);
        let top = screen.top()
            + dp(self.padding).min(screen.height())
            + dp(Self::VERTICAL_PADDING)
            + dp(self.top) * progress;
        // Compose measures endSpace in integer physical pixels, truncating
        // after applying the transition. Its cancel translation stays continuous.
        let end_space = (54. * density * progress).trunc() / density;
        let width = (right - left - end_space).max(0.);
        let field_x = if self.rtl { right - width } else { left };
        let height = dp(Self::BAR_HEIGHT);
        let field = Rect::from_min_size(pos2(field_x, top), vec2(width, height));
        let x = height * 0.5 - 66. * (1. - progress);
        let center = pos2(
            if self.rtl { left + x } else { right - x },
            field.center().y,
        );
        (
            field,
            Rect::from_center_size(center, Vec2::splat(height * progress)),
        )
    }

    fn header(&self, ui: &Ui, screen: Rect, alpha: f32, color: Color32) {
        if alpha <= 0.001 || !screen.is_positive() || !ui.is_rect_visible(screen) {
            return;
        }
        let density = ui.ctx().pixels_per_point();
        let bar = self.padding
            + Self::BAR_HEIGHT
            + 2. * Self::VERTICAL_PADDING
            + Self::PROGRESSIVE_BLUR_OVERHANG;
        let top = (self.top * density).round();
        let height = ((top + (bar * density).round()) / density).min(screen.height());
        let band = Rect::from_min_size(screen.min, vec2(screen.width(), height));
        if !ui.is_rect_visible(band) {
            return;
        }
        if let Some(id) = self.progressive.filter(|_| self.blur) {
            if let Some(capture) = self.capture {
                ui.painter().add(egui::Shape::Callback(capture(ui, id)));
            }
            let screen = ui.ctx().screen_rect();
            let opacity = ui.opacity();
            let meshes = if alpha == 1. && opacity == 1. {
                let key = HeaderKey {
                    screen,
                    band,
                    id,
                    color,
                };
                ui.memory_mut(|m| m.caches.cache::<HeaderCache>().get(key))
            } else {
                header_meshes(screen, band, id, color, alpha, opacity).map(Arc::new)
            };
            for mesh in meshes {
                ui.painter().add(egui::Shape::Mesh(mesh));
            }
        } else {
            let mut mesh = Mesh::default();
            mesh.reserve_vertices(8);
            mesh.reserve_triangles(6);
            let inset = (top / (height * density).max(1.)).min(0.8);
            for (t, weight) in [(0., 1.), (inset, 1.), (0.82, 0.85), (1., 0.)] {
                let y = screen.top() + t * height;
                let c = color.gamma_multiply(alpha * weight);
                mesh.colored_vertex(pos2(screen.left(), y), c);
                mesh.colored_vertex(pos2(screen.right(), y), c);
            }
            for i in [0, 2, 4] {
                mesh.add_triangle(i, i + 1, i + 2);
                mesh.add_triangle(i + 2, i + 1, i + 3);
            }
            ui.painter().add(mesh);
        }
    }

    fn pill(&self, ui: &Ui, rect: Rect, glass: f32, color: Color32) {
        if !rect.is_positive() {
            return;
        }
        let radius = 0.5 * rect.height();
        if self.threshold.is_some() || glass < 1. {
            fill_squircle(ui.painter(), rect, radius, color);
        }
        if let Some(texture) = self.backdrop.filter(|_| glass > 0.001) {
            GlassSurface::new()
                .backdrop_texture(texture)
                .corner_radius(radius)
                .stroke(self.stroke)
                .shadow(self.shadow)
                .surface_alpha(glass)
                .paint(ui, rect);
        }
    }

    // The decorator measures fixed icons first and gives the remaining
    // width to the text. Round each Dp size before placing the row.
    fn editor_parts(&self, rect: Rect, clear: bool, density: f32) -> (Rect, Rect, Rect) {
        let dp = |x: f32| (x * density).round() / density;
        let pad = dp(16.).min(rect.width() * 0.5);
        let gap = dp(8.);
        let inside = rect.width() - 2. * pad;
        let lens = dp(28.).min(inside);
        let button = dp(24.).min((inside - lens - gap).max(0.));
        let icon = |side: f32, right: bool| {
            let x = if right {
                rect.right() - pad - side * 0.5
            } else {
                rect.left() + pad + side * 0.5
            };
            Rect::from_center_size(pos2(x, rect.center().y), Vec2::splat(side))
        };
        let start = pad + (lens + gap).min(inside);
        let end = pad + if clear { button + gap } else { 0. };
        let width = (rect.width() - start - end).max(0.);
        let x = if self.rtl {
            rect.right() - start - width
        } else {
            rect.left() + start
        };
        let edit = Rect::from_min_size(pos2(x, rect.top()), vec2(width, rect.height()));
        (icon(lens, self.rtl), edit, icon(button, !self.rtl))
    }

    fn editor(
        &self,
        ui: &mut Ui,
        rect: Rect,
        query: &mut String,
        state: &mut Transition,
    ) -> (Response, Option<Response>, bool) {
        let id = self.id.with("query");
        let p = Colors::of(ui);
        let hint = p.on_surface_container_high;
        let (lens, text, target) =
            self.editor_parts(rect, !query.is_empty(), ui.pixels_per_point());
        let pad = ui.interact(
            rect,
            id.with("pad"),
            Sense::click() - Sense::focusable_noninteractive(),
        );
        if lens.is_positive() {
            self.search_icon.paint(ui.painter(), lens, hint);
        }
        // Expose the capsule's original bounds under the query ID, including
        // for hosts tracking its position via Context::read_response.
        let margin = Margin {
            left: (text.left() - rect.left()).round() as i8,
            right: (rect.right() - text.right()).round() as i8,
            top: 0,
            bottom: 0,
        };
        let mut edit = ui.new_child(
            UiBuilder::new()
                .id_salt(id)
                .max_rect(rect)
                .layout(Layout::top_down(Align::Min)),
        );
        // TextEdit keeps a 24-point minimum line even in tighter spaces.
        // Clip it to the weighted slot so it cannot cover either control.
        edit.shrink_clip_rect(text.expand(1.).intersect(rect));
        let visuals = edit.visuals_mut();
        visuals.selection.bg_fill = p.primary.gamma_multiply(0.22);
        visuals.selection.stroke.color = p.primary;
        visuals.text_cursor.stroke.color = p.primary;
        if state.focus_pending && !ui.is_sizing_pass() {
            ui.memory_mut(|m| m.request_focus(id));
            state.focus_pending = false;
        }
        let keep_focus = state.expanded
            && ui.input(|i| i.pointer.any_pressed())
            && ui.memory(|m| m.has_focus(id) && m.allows_interaction(ui.layer_id()));
        let style = TextStyles::of(ui).body1;
        let font = style.font_id(ui);
        let mut decoration = 0..0;
        let label = if query.is_empty() {
            if !self.label.is_empty() && text.is_positive() && edit.is_rect_visible(text) {
                let galley = style.layout_galley(&edit, self.label, hint, f32::INFINITY);
                decoration = hint::paint(&edit, text, self.rtl, style, hint, galley);
            }
            hint::semantics(&edit, self.label)
        } else {
            // A deletion can empty the query during the edit. In that case
            // let TextEdit reveal the hint immediately under its own caret.
            RichText::new(self.label)
                .font(font.clone())
                .color(hint)
                .into()
        };
        let (mut field, submitted, preediting) = edit_query(
            &mut edit,
            id,
            query,
            state.expanded,
            margin,
            font,
            |editor| {
                editor
                    .hint_text(label)
                    .text_color(p.on_surface)
                    .min_size(vec2(0., rect.height()))
                    .vertical_align(Align::Center)
                    .horizontal_align(if self.rtl { Align::Max } else { Align::Min })
            },
        );
        if preediting || !query.is_empty() {
            hint::hide(&edit, decoration);
        }
        field.rect = rect;
        field.interact_rect = rect.intersect(ui.clip_rect());
        // egui blurs on pointer down. A drag through the results should
        // leave the keyboard alone, and a background tap only hides it.
        if pad.clicked() || (keep_focus && ui.memory(|m| m.focused().is_none())) {
            field.request_focus();
            ui.ctx().request_repaint();
        }
        if field.has_focus() {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    id,
                    egui::EventFilter {
                        escape: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        ..Default::default()
                    },
                )
            });
        }
        if submitted {
            state.ime_hidden = true;
        } else if preediting
            || pad.clicked()
            || field.clicked()
            || field.changed()
            || field.gained_focus()
        {
            state.ime_hidden = false;
        }
        let clear = (!query.is_empty() && target.is_positive()).then(|| {
            let clear = SearchClearButton::new().show_at(
                ui,
                self.id.with("clear"),
                target,
                target.center(),
                1.,
            );
            if clear.clicked() {
                field.output_event(egui::output::OutputEvent::ValueChanged(
                    WidgetInfo::text_edit(field.enabled(), query.as_str(), "", self.label),
                ));
                query.clear();
                field.mark_changed();
                field.request_focus();
                state.ime_hidden = false;
                reset_query(ui.ctx(), id);
            }
            clear
        });
        if field.changed() || submitted {
            ui.ctx().request_repaint();
        }
        if field.has_focus() {
            ui.output_mut(|o| {
                if state.ime_hidden {
                    o.ime = None;
                } else if keep_focus && o.ime.is_none() {
                    // Carry the last cursor bounds through the press frame.
                    o.ime = state.ime;
                } else {
                    state.ime = o.ime;
                }
            });
        }
        (field, clear, submitted)
    }

    /// Opens and focuses a fresh query on entry. Clearing refocuses the
    /// editor, Enter hides the keyboard, and Cancel, Escape or Back closes
    /// search. A result can dismiss the overlay by calling `ui.close()`.
    pub fn show<R>(
        self,
        ctx: &Context,
        expanded: &mut bool,
        query: &mut String,
        content: impl FnOnce(&mut Ui, &str) -> R,
    ) -> Option<GlassSearchResponse<R>> {
        let now = ctx.input(|i| i.time);
        let animate = ctx.style().animation_time > 0.;
        let previous = self.transition(ctx);
        let mut state = previous.unwrap_or_default();
        state.frame = ctx.cumulative_frame_nr();
        let edit_id = self.id.with("query");
        if previous.is_none() || state.expanded != *expanded {
            state.switch(*expanded, now, animate);
            query.clear();
            reset_query(ctx, edit_id);
            if !*expanded && previous.is_some() {
                self.release_focus(ctx);
            }
        }
        let sample = state.sample(now, animate);
        if !*expanded && sample.progress <= 1. / 255. {
            // Keep the mounted, closed state. Hoisted queries are cleared on
            // first composition and expansion changes, not on every frame.
            state.band = None;
            state.material = None;
            ctx.data_mut(|d| d.insert_temp(self.id, state));
            return None;
        }
        let fade = |slot: &mut Option<HeaderFade>, visible, duration| {
            let value = HeaderFade::update(slot, visible, now, duration, animate);
            if value != f32::from(visible) {
                ctx.request_repaint();
            }
            value
        };
        let band = fade(
            &mut state.band,
            *expanded && self.offset * ctx.pixels_per_point() > 0.5,
            0.1,
        );
        let has_glass = self.blur && self.backdrop.is_some();
        let glass = if let Some(limit) = self.threshold.filter(|_| has_glass) {
            fade(&mut state.material, *expanded && self.offset > limit, 0.45)
        } else {
            state.material = None;
            f32::from(has_glass)
        };
        let screen = ctx.screen_rect();
        let (field_rect, cancel_rect) =
            self.rectangles(screen, sample.progress, ctx.pixels_per_point());
        let area = Modal::default_area(self.id)
            .anchor(Align2::LEFT_TOP, Vec2::ZERO)
            .default_size(screen.size())
            .constrain(false)
            .fade_in(false);
        let topmost = ctx.memory(|m| m.top_modal_layer().is_none_or(|id| id == area.layer()));
        let active = *expanded && topmost && !Popup::is_any_open(ctx);
        if active {
            cancel_query_escape(ctx, edit_id);
        }
        let escape = state.escape.released(ctx, active);
        let back = active
            && ctx.input_mut(|i| {
                i.focused
                    && (i.consume_key(Modifiers::NONE, Key::BrowserBack)
                        || i.pointer.button_pressed(PointerButton::Extra1))
            });
        let modal = Modal::new(self.id)
            .area(area)
            .frame(Frame::NONE)
            .backdrop_color(Color32::TRANSPARENT)
            .show(ctx, |ui| {
                let p = Colors::of(ui);
                ui.set_min_size(screen.size());
                ui.set_clip_rect(screen);
                if !state.expanded {
                    let opacity = ui.opacity();
                    ui.disable();
                    ui.set_opacity(opacity);
                }
                ui.painter()
                    .rect_filled(screen, 0., p.surface.gamma_multiply(sample.progress));
                ui.multiply_opacity(sample.progress);
                let mut body = screen;
                body.max.y = (screen.bottom() - self.ime).max(screen.top());
                let shield = ui.interact(
                    screen,
                    self.id.with("background"),
                    Sense::click() - Sense::focusable_noninteractive(),
                );
                let controls = egui::LayerId::new(ui.layer_id().order, self.id.with("controls"));
                ctx.set_sublayer(ui.layer_id(), controls);
                let mut header = ui.new_child(
                    UiBuilder::new()
                        .id_salt("header")
                        .layer_id(controls)
                        .max_rect(body),
                );
                header.shrink_clip_rect(body);
                self.header(&header, body, band, p.surface);
                self.pill(&header, field_rect, glass, p.surface_container_high);
                // Process edits before filtering the result list. The header
                // still paints above the scrolling results on its sublayer.
                let (field, clear, submitted) =
                    self.editor(&mut header, field_rect, query, &mut state);
                if state.expanded && shield.clicked() {
                    state.ime_hidden = true;
                    ui.output_mut(|o| o.ime = None);
                }
                let mut results = ui.new_child(UiBuilder::new().id_salt("results").max_rect(body));
                results.shrink_clip_rect(body);
                results.painter().rect_filled(body, 0., p.surface);
                let inner = content(&mut results, query);
                let mut action =
                    header.new_child(UiBuilder::new().id_salt("action").max_rect(cancel_rect));
                let filter = self
                    .filter
                    .filter(|_| self.blur && sample.cancel > 0. && sample.cancel < 0.99);
                let layer = filter.map(|_| action.painter().add(egui::Shape::Noop));
                if layer.is_none() {
                    action.multiply_opacity(sample.cancel);
                }
                let cancel = button(&mut action, cancel_rect, self.id.with("cancel"), "Cancel");
                self.pill(&action, cancel_rect, glass, p.surface_container_high);
                let icon = Rect::from_center_size(
                    cancel_rect.center(),
                    Vec2::splat(28. * sample.progress),
                );
                self.close_icon.paint(action.painter(), icon, p.on_surface);
                if cancel.is_pointer_button_down_on() || cancel.has_focus() {
                    action.painter().circle_filled(
                        cancel_rect.center(),
                        cancel_rect.width() * 0.5,
                        p.on_surface.gamma_multiply(0.08),
                    );
                }
                if let (Some(slot), Some(filter)) = (layer, filter) {
                    filter(
                        action.painter(),
                        slot,
                        cancel_rect,
                        sample.cancel,
                        50. * (1. - sample.cancel),
                    );
                } else if let Some(id) = self
                    .foreground
                    .filter(|_| self.blur && sample.cancel > 0. && sample.cancel < 0.99)
                {
                    blurred(
                        &action,
                        id,
                        cancel_rect.intersect(screen),
                        1. - sample.cancel,
                    );
                }
                GlassSearchResponse {
                    inner,
                    field,
                    clear,
                    cancel,
                    submitted,
                    progress: sample.progress,
                }
            });
        if *expanded
            && (escape || back || modal.response.should_close() || modal.inner.cancel.clicked())
        {
            *expanded = false;
            query.clear();
            state.switch(false, now, animate);
            self.release_focus(ctx);
            reset_query(ctx, edit_id);
            ctx.request_repaint();
        }
        if state.focus_pending || (animate && now - state.start < 0.4) {
            ctx.request_repaint();
        }
        ctx.data_mut(|d| d.insert_temp(self.id, state));
        Some(modal.inner)
    }
}

fn button(ui: &mut Ui, rect: Rect, id: Id, name: &str) -> Response {
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, response.enabled(), name));
    response
}

// Scrolling changes pixels in the capture, not the UVs or the mask. Share
// only steady-state geometry and let FrameCache evict it on the first
// unused frame. The capture callback above still runs on every visible pass.
#[derive(Clone, Copy)]
struct HeaderKey {
    screen: Rect,
    band: Rect,
    id: TextureId,
    color: Color32,
}

impl Hash for HeaderKey {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        for rect in [self.screen, self.band] {
            for v in [rect.left(), rect.top(), rect.right(), rect.bottom()] {
                v.to_bits().hash(state);
            }
        }
        self.id.hash(state);
        self.color.hash(state);
    }
}

#[derive(Default)]
struct HeaderComputer;

type HeaderCache = egui::cache::FrameCache<[Arc<Mesh>; 2], HeaderComputer>;

impl egui::cache::ComputerMut<HeaderKey, [Arc<Mesh>; 2]> for HeaderComputer {
    fn compute(&mut self, key: HeaderKey) -> [Arc<Mesh>; 2] {
        header_meshes(key.screen, key.band, key.id, key.color, 1., 1.).map(Arc::new)
    }
}

// progressiveTextureBlur folds the surface tint into the same ramp as the
// blur. Sample the cubic ramp finely enough to keep interpolation error
// below one 8-bit step, including at the transparent lower edge.
fn header_meshes(
    screen: Rect,
    band: Rect,
    texture: TextureId,
    color: Color32,
    alpha: f32,
    parent: f32,
) -> [Mesh; 2] {
    let mut image = Mesh::with_texture(texture);
    let mut tint = Mesh::default();
    const STEPS: u32 = 16;
    image.reserve_vertices(2 * (STEPS as usize + 1));
    image.reserve_triangles(2 * STEPS as usize);
    tint.reserve_vertices(2 * (STEPS as usize + 1));
    let surface = color.to_opaque();
    for row in 0..=STEPS {
        let y = egui::lerp(band.y_range(), row as f32 / STEPS as f32);
        let strength = crate::ProgressiveBlur::TOP.strength(band, pos2(band.left(), y));
        let amount = 0.3 * strength;
        // The tint draws over the image. Compensate its coverage so fading
        // the two draws matches fading the composite as one layer.
        let source = alpha * (1. - amount) / (1. - parent * alpha * amount);
        for x in [band.left(), band.right()] {
            let pos = pos2(x, y);
            image.vertices.push(egui::epaint::Vertex {
                pos,
                uv: ((pos - screen.min) / screen.size()).to_pos2(),
                color: Color32::WHITE.gamma_multiply(source),
            });
            tint.colored_vertex(pos, surface.gamma_multiply(alpha * amount));
        }
        if row > 0 {
            let i = 2 * (row - 1);
            image.add_triangle(i, i + 1, i + 2);
            image.add_triangle(i + 2, i + 1, i + 3);
        }
    }
    tint.indices.clone_from(&image.indices);
    [image, tint]
}

fn blurred(ui: &Ui, texture: TextureId, rect: Rect, opacity: f32) {
    let screen = ui.ctx().screen_rect();
    if rect.is_positive() && screen.is_positive() {
        let uv = Rect::from_min_max(
            ((rect.min - screen.min) / screen.size()).to_pos2(),
            ((rect.max - screen.min) / screen.size()).to_pos2(),
        );
        ui.painter()
            .image(texture, rect, uv, Color32::WHITE.gamma_multiply(opacity));
    }
}

#[cfg(test)]
mod tests;
