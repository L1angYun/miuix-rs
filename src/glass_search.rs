// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Apache-2.0 GlassSearchOverlay.kt and SearchClearButton.kt.

//! Full-screen search with a glass input, animated cancellation and a scrolling header.

use crate::{
    Colors, SearchClearButton, Symbol,
    glass_popup::GlassPopupFilter,
    input::query::{edit_query, may_insert, prepare_query_escape, reset_query},
    symbols::SymbolWeights,
    typography::TextStyles,
};
use egui::{
    Align, Align2, Color32, Context, CursorIcon, Event, Frame, Id, Key, Layout, Margin, Mesh,
    Modal, Modifiers, PointerButton, Popup, Rect, Response, Sense, TextureId, Ui, UiBuilder, Vec2,
    WidgetInfo, WidgetType, pos2, vec2,
};
use std::{hash::Hash, sync::Arc};

pub(crate) mod hint;
mod pill;

/// Pairs Escape presses with releases for a single search overlay.
///
/// Store one per overlay and reset it when expansion changes. A higher layer
/// may consume the press and disappear before the release reaches this layer.
#[derive(Clone, Copy, Default)]
pub struct SearchEscape {
    held_frame: Option<u64>,
}

impl SearchEscape {
    /// Consume system Back on the active search layer. Only a fresh key or
    /// mouse press dismisses search. A held key can outlive the popup that
    /// consumed its first press, and the aggregate pointer flag survives
    /// removal of the corresponding input event.
    pub fn consume_system_back(ctx: &Context) -> bool {
        ctx.input_mut(|input| {
            if !input.focused {
                return false;
            }
            let mut fresh = false;
            input.events.retain(|event| match *event {
                Event::Key {
                    key: Key::BrowserBack,
                    pressed: true,
                    repeat,
                    modifiers,
                    ..
                } if modifiers.matches_logically(Modifiers::NONE) => {
                    fresh |= !repeat;
                    false
                }
                Event::PointerButton {
                    button: PointerButton::Extra1,
                    pressed: true,
                    ..
                } => {
                    fresh = true;
                    false
                }
                _ => true,
            });
            fresh
        })
    }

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

#[derive(Clone, Copy, Default, PartialEq)]
struct Sample {
    progress: f32,
    cancel: f32,
    page_fade: f32,
    blur: f32,
}

impl Sample {
    fn endpoint(expanded: bool) -> Self {
        let target = f32::from(expanded);
        Self {
            progress: target,
            cancel: target,
            page_fade: target,
            blur: target,
        }
    }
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
    start: Option<f64>,
    awaiting_frame: bool,
    focus_pending: bool,
    cleared_at: Option<f64>,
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
    const DURATION: f32 = 0.4;

    fn sample(&self, now: f64, animate: bool) -> Sample {
        // Geometry is the last track to finish. The app bar and page also
        // sample this transition while the overlay stays closed.
        if self.awaiting_frame && animate {
            return self.from;
        }
        let Some(start) = self.start.filter(|_| animate) else {
            return Sample::endpoint(self.expanded);
        };
        let time = (now - start).max(0.) as f32;
        if time >= Self::DURATION {
            return Sample::endpoint(self.expanded);
        }
        let target = f32::from(self.expanded);
        let blend = |from, progress| egui::lerp(from..=target, progress);
        let delay = if self.expanded { 0.1 } else { 0. };
        Sample {
            progress: blend(self.from.progress, geometry(time / Self::DURATION)),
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
        self.awaiting_frame = false;
        self.expanded = expanded;
        self.start = (animate && self.from != Sample::endpoint(expanded)).then_some(now);
        self.focus_pending = expanded;
        self.cleared_at = None;
        self.ime_hidden = !expanded;
        self.ime = None;
        self.escape = SearchEscape::default();
    }

    fn defer_start(&mut self) {
        self.awaiting_frame = self.start.take().is_some();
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
    backdrop_capture: Option<fn(&Ui, TextureId) -> egui::PaintCallback>,
    progressive: Option<TextureId>,
    capture: Option<fn(&Ui, TextureId) -> egui::PaintCallback>,
    foreground: Option<TextureId>,
    filter: Option<GlassPopupFilter>,
    blur: bool,
    effects: crate::glass_rail::PillEffects,
    stroke_blend: crate::EdgeBlendMode,
    rtl: bool,
    search_icon: Symbol,
    close_icon: Symbol,
    defer_entry: bool,
    retain_session: bool,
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
            backdrop_capture: None,
            progressive: None,
            capture: None,
            foreground: None,
            filter: None,
            blur: true,
            effects: crate::glass_rail::PillEffects::default(),
            stroke_blend: crate::EdgeBlendMode::Plus,
            rtl: false,
            search_icon: Symbol::Search,
            close_icon: Symbol::Close,
            defer_entry: false,
            retain_session: false,
        }
    }

    pub fn label(mut self, label: &'a str) -> Self {
        self.label = label;
        self
    }

    /// If the page requested search during this frame, start the entry
    /// animation on the next frame clock tick. The modal and editor still
    /// mount immediately. This has no effect with reduced motion.
    pub fn defer_entry(mut self, defer: bool) -> Self {
        self.defer_entry = defer;
        self
    }

    /// A pager may retain an expanded editor while skipping its offscreen
    /// frames. Set this on return to keep the same query, selection and
    /// transition. A new search should use the default fresh mount.
    pub fn retain_session(mut self, retained: bool) -> Self {
        self.retain_session = retained;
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

    /// Mark the results as the shared source for both glass pills, before
    /// the progressive band and solid pill fills. The renderer should use
    /// this draw-list position for both reads of [Self::backdrop_texture],
    /// even when Cancel is in a foreground filter. The UI spans the results
    /// viewport, excluding the keyboard.
    pub fn backdrop_capture(mut self, capture: fn(&Ui, TextureId) -> egui::PaintCallback) -> Self {
        self.backdrop_capture = Some(capture);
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

    /// Restore the themed Middle stroke on both glass pills, or disable it.
    pub fn stroke(mut self, enabled: bool) -> Self {
        self.effects.stroke = (!enabled).then_some(None);
        self
    }

    /// Override the input and Cancel strokes, or pass `None` to omit them.
    /// The last call to this method or [Self::stroke] wins.
    pub fn edge_stroke(mut self, stroke: impl Into<Option<crate::EdgeStroke>>) -> Self {
        self.effects.stroke = Some(stroke.into());
        self
    }

    /// Composite the stroke with additive light (default) or source-over.
    pub fn stroke_blend_mode(mut self, blend: crate::EdgeBlendMode) -> Self {
        self.stroke_blend = blend;
        self
    }

    /// Restore the floating shadow on both glass pills, or disable it.
    pub fn shadow(self, enabled: bool) -> Self {
        self.shadow_style(enabled.then_some(crate::GlassShadow::FLOAT))
    }

    /// Override the shadow on both glass pills. Pass `None` to omit it.
    /// The last call to this method or [Self::shadow] wins.
    pub fn shadow_style(mut self, shadow: impl Into<Option<crate::GlassShadow>>) -> Self {
        self.effects.shadow = shadow.into();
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
        if self.retain_session && state.expanded {
            // Reacquire focus before the next edit. A held Escape and cursor
            // coordinates from the hidden page do not belong to this frame.
            return Some(Transition {
                focus_pending: true,
                escape: SearchEscape::default(),
                ime: None,
                ..state
            });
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
        // size(BarHeight) respects the padded Box's maxWidth. CenterEnd
        // places that measured child before graphicsLayer scales it.
        let action = vec2(height.min(right - left), height);
        let x = action.x * 0.5 - 66. * (1. - progress);
        let center = pos2(
            if self.rtl { left + x } else { right - x },
            field.center().y,
        );
        (field, Rect::from_center_size(center, action * progress))
    }

    fn header(&self, ui: &Ui, screen: Rect, alpha: f32, color: Color32) {
        if alpha <= 0.001
            || ui.opacity() == 0.
            || !screen.is_positive()
            || !ui.is_rect_visible(screen)
        {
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
                crate::presented::get::<_, HeaderComputer, _>(ui.ctx(), key)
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

    // The decorator measures fixed icons first and gives the remaining
    // width to the text. Round each Dp size before placing the row.
    fn editor_parts(&self, rect: Rect, clear: bool, density: f32) -> (Rect, Rect, Rect) {
        let dp = |x: f32| (x * density).round() / density;
        let pad = dp(16.).min(rect.width() * 0.5);
        let gap = dp(8.);
        let inside = rect.width() - 2. * pad;
        // Row constrains each fixed child's width independently of its
        // height. The icon painter fits the image inside that slot.
        let lens = vec2(dp(28.).min(inside), dp(28.));
        let button = vec2(dp(24.).min((inside - lens.x - gap).max(0.)), dp(24.));
        let icon = |size: Vec2, right: bool| {
            let x = if right {
                rect.right() - pad - size.x
            } else {
                rect.left() + pad
            };
            // Row centers a measured child on the physical layout grid.
            // The header's animated translation remains fractional.
            let spare = ((rect.height() - size.y) * density).round();
            let top = rect.top() + (spare * 0.5).round() / density;
            Rect::from_min_size(pos2(x, top), size)
        };
        let start = pad + (lens.x + gap).min(inside);
        let end = pad + if clear { button.x + gap } else { 0. };
        let width = (rect.width() - start - end).max(0.);
        let x = if self.rtl {
            rect.right() - start - width
        } else {
            rect.left() + start
        };
        let edit = Rect::from_min_size(pos2(x, rect.top()), vec2(width, rect.height()));
        (icon(lens, self.rtl), edit, icon(button, !self.rtl))
    }

    // Clearing drops TextEditState (including its private blink epoch).
    // request_focus alone would restart it at app time zero. Until the
    // next interaction use the click time and the host's cursor durations.
    fn blink_after_clear(edit: &mut Ui, cleared_at: f64) -> Option<usize> {
        let elapsed = edit.input(|i| (i.time - cleared_at).max(0.));
        let cursor = &mut edit.visuals_mut().text_cursor;
        let period = cursor.on_duration + cursor.off_duration;
        if !cursor.blink || !period.is_finite() || period <= 0. {
            return None;
        }
        cursor.blink = false;
        let phase = (elapsed % f64::from(period)) as f32;
        let hidden = phase >= cursor.on_duration;
        let next = if hidden { period } else { cursor.on_duration };
        edit.ctx().request_repaint_after_secs(next - phase);
        // Wait for TextEdit to process this batch before hiding anything.
        hidden.then(|| hint::next(edit))
    }

    fn editor(
        &self,
        ui: &mut Ui,
        rect: Rect,
        query: &mut String,
        state: &mut Transition,
        active: bool,
    ) -> (Response, Option<Response>, bool) {
        let id = self.id.with("query");
        let p = Colors::of(ui);
        let hint = p.on_surface_container_high;
        let was_empty = query.is_empty();
        let reserve_clear = !was_empty || (active && may_insert(ui));
        let density = ui.pixels_per_point();
        let (lens, text, target) = self.editor_parts(rect, reserve_clear, density);
        let pad = ui.interact(
            rect,
            id.with("pad"),
            Sense::click() - Sense::focusable_noninteractive(),
        );
        if ui.opacity() > 0. && lens.is_positive() {
            self.search_icon
                .paint_in_box(ui.painter(), lens, hint, SymbolWeights::REGULAR, true);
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
        // With an unbounded desired width TextEdit reserves at least 24 pt.
        // Clipping alone would leave the caret and IME anchor outside the
        // weighted slot. Use the same rounded margins as the editor.
        let line_width = (rect.width() - margin.sum().x).max(0.);
        edit.shrink_clip_rect(text.expand(1.).intersect(rect));
        let visuals = edit.visuals_mut();
        visuals.selection.bg_fill = p.primary.gamma_multiply(0.22);
        visuals.selection.stroke.color = p.primary;
        visuals.text_cursor.stroke.color = p.primary;
        let restoring = active && state.focus_pending && !ui.is_sizing_pass();
        // A click on the decorator can return focus from a result or Cancel.
        // Text arriving with that release belongs to the query already.
        if restoring || (active && pad.clicked()) {
            ui.memory_mut(|m| m.request_focus(id));
            state.focus_pending = false;
        }
        let keep_focus = active
            && ui.input(|i| i.pointer.any_pressed())
            && ui.memory(|m| m.has_focus(id) && m.allows_interaction(ui.layer_id()));
        let style = TextStyles::of(ui).body1;
        let font = style.font_id(ui);
        // The decorator's Text wraps in a weighted Box, even though the
        // query itself is a single line. Keep both its width and ink when
        // a deletion reveals the label during this pass.
        let draw_hint = |ui: &Ui, slot: Rect| {
            if ui.opacity() == 0.
                || self.label.is_empty()
                || !slot.is_positive()
                || !ui.is_rect_visible(slot)
            {
                return 0..0;
            }
            let galley = style.layout_galley(ui, self.label, hint, slot.width());
            hint::paint(ui, slot, self.rtl, style, hint, galley)
        };
        let decoration = (!reserve_clear).then(|| draw_hint(&edit, text));
        let editor_start = reserve_clear.then(|| hint::next(&edit));
        let label = hint::semantics(&edit, self.label);
        let hidden_caret = state
            .cleared_at
            .filter(|_| active && was_empty && !restoring && ui.input(|i| i.focused))
            .and_then(|start| Self::blink_after_clear(&mut edit, start));
        let (mut field, submitted, preediting) =
            edit_query(&mut edit, id, query, active, margin, font, |editor| {
                editor
                    .desired_width(line_width)
                    .hint_text(label)
                    .text_color(p.on_surface)
                    .min_size(vec2(0., rect.height()))
                    .vertical_align(Align::Center)
                    .horizontal_align(if self.rtl { Align::Max } else { Align::Min })
            });
        if (preediting || !query.is_empty())
            && let Some(decoration) = decoration
        {
            hint::hide(&edit, decoration);
        }
        field.rect = rect;
        field.interact_rect = rect.intersect(ui.clip_rect());
        // egui blurs on pointer down. A drag through the results should
        // leave the keyboard alone, and a background tap only hides it.
        if keep_focus && ui.memory(|m| m.focused().is_none()) {
            field.request_focus();
            ui.ctx().request_repaint();
        }
        if state.cleared_at.is_some()
            && (!active
                || !field.has_focus()
                || field.changed()
                || field.interact_pointer_pos().is_some()
                || field.clicked()
                || preediting
                || !query.is_empty())
        {
            state.cleared_at = None;
        } else if let Some(start) = hidden_caret {
            // A focused empty editor paints only the caret. The hint was
            // drawn separately and the native IME rectangle stays intact.
            hint::hide(&edit, start..hint::next(&edit));
        }
        if active && field.has_focus() {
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
            || (field.gained_focus() && !restoring)
        {
            state.ime_hidden = false;
        }
        let clear = (!query.is_empty() && target.is_positive()).then(|| {
            // SearchClearButton centers the 20 dp child, then draws from
            // its top left with a scale based on the smaller dimension.
            let height = (20. * density).round() / density;
            let center = target.center() - vec2(0., (height - target.width()).max(0.) * 0.5);
            let clear =
                SearchClearButton::new().show_at(ui, self.id.with("clear"), target, center, 1.);
            if active && clear.clicked() {
                field.output_event(egui::output::OutputEvent::ValueChanged(
                    WidgetInfo::text_edit(field.enabled(), query.as_str(), "", self.label),
                ));
                query.clear();
                field.mark_changed();
                field.request_focus();
                state.ime_hidden = false;
                reset_query(ui.ctx(), id);
                state.cleared_at = Some(ui.input(|i| i.time));
            }
            clear
        });
        if query.is_empty()
            && (!preediting || clear.is_some())
            && let Some(start) = editor_start
        {
            // Clearing, deleting or a batch that inserted nothing leaves
            // the full width for the hint.
            let cleared = clear.is_some();
            if cleared {
                // The old value and clear button were painted before the tap.
                hint::hide(ui, start..hint::next(ui));
            }
            let slot = self.editor_parts(rect, false, ui.pixels_per_point()).1;
            let restored = draw_hint(ui, slot);
            if !cleared && !restored.is_empty() {
                hint::raise_editor(ui, start..restored.start);
            }
        }
        // Results receive the edited query in this pass. Only a change in
        // the trailing slot needs a new measurement of the field.
        if was_empty != query.is_empty() || submitted {
            ui.ctx().request_repaint();
        }
        // TextEdit still writes IME bounds for a logically focused editor
        // while the window is inactive. Keep the last keyboard intent.
        if active && ui.memory(|m| m.has_focus(id)) {
            let hide = state.ime_hidden || !ui.input(|i| i.focused);
            ui.output_mut(|o| {
                if hide {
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
        let frame = ctx.cumulative_frame_nr();
        // A second layout pass is still part of the triggering frame.
        if state.awaiting_frame && (state.frame != frame || !animate) {
            state.awaiting_frame = false;
            state.start = animate.then_some(now);
        }
        state.frame = frame;
        let edit_id = self.id.with("query");
        if previous.is_none() || state.expanded != *expanded {
            state.switch(*expanded, now, animate);
            if self.defer_entry && *expanded {
                state.defer_start();
            }
            query.clear();
            reset_query(ctx, edit_id);
            if !*expanded && previous.is_some() {
                self.release_focus(ctx);
            }
        }
        // The shield can disappear before the page finishes restoring its
        // scale or opacity, especially after an interrupted opening. Keep
        // the page moving, but never re-arm a tween after reduced motion.
        if state.awaiting_frame {
            ctx.request_repaint();
        } else if let Some(start) = state.start {
            if animate && ((now - start) as f32) < Transition::DURATION {
                ctx.request_repaint();
            } else {
                state.start = None;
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
            prepare_query_escape(ctx, edit_id);
        }
        let escape = state.escape.released(ctx, active);
        let back = active && SearchEscape::consume_system_back(ctx);
        let modal = Modal::new(self.id)
            .area(area)
            .frame(Frame::NONE)
            .backdrop_color(Color32::TRANSPARENT)
            .show(ctx, |ui| {
                let p = Colors::of(ui);
                ui.set_min_size(screen.size());
                ui.set_clip_rect(screen);
                if !active {
                    // Scope the input guard to the results as well as the
                    // header. A focused result can be clicked with Enter.
                    state.focus_pending |= state.expanded && ui.memory(|m| m.has_focus(edit_id));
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
                let visible = |rect: Rect, scale: f32| {
                    header.opacity() > 0.
                        && body.is_positive()
                        && rect.is_positive()
                        && header.is_rect_visible(self.pill_bounds(&header, rect, glass, scale))
                };
                let paint_field = visible(field_rect, 1.);
                let paint_cancel = sample.cancel > 0. && visible(cancel_rect, sample.progress);
                if glass > 0.001
                    && (paint_field || paint_cancel)
                    && let Some((capture, texture)) = self.backdrop_capture.zip(self.backdrop)
                {
                    header
                        .painter()
                        .add(egui::Shape::Callback(capture(&header, texture)));
                }
                self.header(&header, body, band, p.surface);
                if paint_field {
                    self.pill(&header, field_rect, glass, p.surface_container_high);
                }
                // Process edits before filtering the result list. The header
                // still paints above the scrolling results on its sublayer.
                let (field, clear, submitted) =
                    self.editor(&mut header, field_rect, query, &mut state, active);
                if active && shield.clicked() {
                    state.ime_hidden = true;
                    ui.output_mut(|o| o.ime = None);
                }
                let mut results = ui.new_child(UiBuilder::new().id_salt("results").max_rect(body));
                results.shrink_clip_rect(body);
                results.painter().rect_filled(body, 0., p.surface);
                let inner = content(&mut results, query);
                let mut action =
                    header.new_child(UiBuilder::new().id_salt("action").max_rect(cancel_rect));
                // The translated target is live during the 100 ms alpha
                // delay. Only build its material and icon once visible.
                let cancel = button(&mut action, cancel_rect, self.id.with("cancel"), "Cancel");
                // Compose Desktop blurs the query on a Cancel press, even if
                // the pointer subsequently leaves the button. Only a completed
                // click dismisses the overlay and clears the query.
                if active && cancel.is_pointer_button_down_on() && field.has_focus() {
                    field.surrender_focus();
                    header.output_mut(|o| o.ime = None);
                    header.ctx().request_repaint();
                }
                if paint_cancel {
                    self.paint_cancel(&mut action, &cancel, sample, glass, &p);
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
        let cancelled = active && modal.inner.cancel.clicked();
        if *expanded && (escape || back || modal.response.should_close() || cancelled) {
            *expanded = false;
            query.clear();
            state.switch(false, now, animate);
            // The Cancel action changes the hoisted state after the page and
            // overlay have sampled this frame. Compose starts both animations
            // at the next frame clock tick. Drop any remaining focus here.
            if cancelled {
                state.defer_start();
            }
            self.release_focus(ctx);
            reset_query(ctx, edit_id);
            ctx.request_repaint();
        }
        if active && state.focus_pending {
            ctx.request_repaint();
        }
        ctx.data_mut(|d| d.insert_temp(self.id, state));
        Some(modal.inner)
    }

    fn paint_cancel(
        &self,
        ui: &mut Ui,
        cancel: &Response,
        sample: Sample,
        glass: f32,
        colors: &Colors,
    ) {
        let rect = cancel.rect;
        let blur = self.blur && sample.cancel < 0.99;
        let filter = self.filter.filter(|_| blur);
        let slot = filter.map(|_| ui.painter().add(egui::Shape::Noop));
        if slot.is_none() {
            ui.multiply_opacity(sample.cancel);
        }
        self.scaled_pill(
            ui,
            rect,
            glass,
            colors.surface_container_high,
            sample.progress,
        );
        // Compose scales the 28 dp Icon's layer. Keep one fitted raster for
        // the entire transition instead of uploading a new size every frame.
        let first = (sample.progress < 1.).then(|| egui::layers::ShapeIdx(hint::next(ui)));
        let density = ui.pixels_per_point();
        let measured = (rect.size() * (density / sample.progress)).round() / density;
        let icon = Rect::from_center_size(rect.center(), measured.min(Vec2::splat(28.)));
        self.close_icon.paint_in_box(
            ui.painter(),
            icon,
            colors.on_surface,
            SymbolWeights::REGULAR,
            true,
        );
        if let Some(first) = first {
            crate::press_feedback::sink(ui, first, rect.center(), sample.progress);
        }
        if cancel.is_pointer_button_down_on() || cancel.has_focus() {
            let fill = colors.on_surface.gamma_multiply(0.08);
            let radius = rect.width() * 0.5;
            if measured.x < measured.y {
                crate::geometry::fill_squircle(ui.painter(), rect, radius, fill);
            } else {
                ui.painter().circle_filled(rect.center(), radius, fill);
            }
        }
        if let (Some(slot), Some(filter)) = (slot, filter) {
            filter(
                ui.painter(),
                slot,
                self.pill_bounds(ui, rect, glass, sample.progress),
                sample.cancel,
                50. * (1. - sample.cancel),
            );
        } else if let Some(id) = self.foreground.filter(|_| blur) {
            blurred(
                ui,
                id,
                self.pill_bounds(ui, rect, glass, sample.progress)
                    .intersect(ui.ctx().screen_rect()),
                1. - sample.cancel,
            );
        }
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
