// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//
// Adapted from GlassTabRow.kt, GlassMotion.kt and NavigationDragTarget.kt.

use super::{available_width, outline};
use crate::{
    EdgeStroke, GlassShadow, GlassShape, Palette,
    geometry::fill_squircle,
    glass::{nav_content, navigation_events},
    nav::mix_oklab,
    navigation::{centered, weighted_slot},
    typography::{TextStyle, TextStyles, paint_galley, platform_dp, uses_platform_metrics},
};
use egui::{
    Align, Color32, CursorIcon, EventFilter, Id, Key, Layout, Modifiers, Pos2, Rect, Response,
    ScrollArea, Sense, Shape, Stroke, TextureId, TouchPhase, Ui, UiBuilder, Vec2, Widget,
    WidgetInfo, WidgetType, cache::FramePublisher, emath::GuiRounding, pos2, response::Flags,
    scroll_area::ScrollBarVisibility, vec2,
};

const SIDE: f32 = 16.;
const SHADOW_PADDING: f32 = GlassShadow::FLOAT.radius / 3.;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum LayoutMode {
    Pills,
    Scroll,
    Segmented,
}

/// Equal-width, individually tinted glass capsules. Use [`Self::scrollable`]
/// for label-sized pills or [`Self::segmented`] for a single draggable track.
/// Pointer selection commits on release. Escape cancels a preview.
#[must_use = "Add the tab row with ui.add(...)"]
pub struct GlassTabRow<'a> {
    selected: &'a mut usize,
    labels: &'a [&'a str],
    on_select: Option<Box<dyn FnMut(usize) + 'a>>,
    mode: LayoutMode,
    neutral: bool,
    drag_to_select: bool,
    touch_slop: Option<f32>,
    dynamic: Option<bool>,
    track_color: Option<Color32>,
    texture: Option<TextureId>,
    ramp: f32,
    width: Option<f32>,
    height: Option<f32>,
    gap: Option<f32>,
    min_tab_width: f32,
    stroke: bool,
    shadow: bool,
}

impl<'a> GlassTabRow<'a> {
    pub const HEIGHT: f32 = 40.;
    pub const NEUTRAL_HEIGHT: f32 = 35.;

    pub fn new(selected: &'a mut usize, labels: &'a [&'a str]) -> Self {
        Self {
            selected,
            labels,
            on_select: None,
            mode: LayoutMode::Pills,
            neutral: false,
            drag_to_select: false,
            touch_slop: None,
            dynamic: None,
            track_color: None,
            texture: None,
            ramp: 1.,
            width: None,
            height: None,
            gap: None,
            min_tab_width: 76.,
            stroke: true,
            shadow: true,
        }
    }

    pub fn backdrop_texture(mut self, id: TextureId) -> Self {
        self.texture = Some(id);
        self
    }

    /// Notify the caller on every activation, including a reselected tab.
    /// Only a change to the selected index marks the response as changed.
    pub fn on_select(mut self, select: impl FnMut(usize) + 'a) -> Self {
        self.on_select = Some(Box::new(select));
        self
    }

    /// Blend from the opaque resting colors to the supplied glass material.
    pub fn surface_alpha(mut self, alpha: f32) -> Self {
        if alpha.is_finite() {
            self.ramp = alpha.clamp(0., 1.);
        }
        self
    }

    /// Use the shorter neutral gray pills.
    pub fn neutral(mut self, enabled: bool) -> Self {
        self.neutral = enabled;
        self
    }

    pub fn dynamic_color(mut self, enabled: bool) -> Self {
        self.dynamic = Some(enabled);
        self
    }

    /// Resting fill for the segmented track. The backdrop replaces it as
    /// [Self::surface_alpha] increases. Individual pills are unchanged.
    pub fn track_color(mut self, color: Color32) -> Self {
        self.track_color = Some(color);
        self
    }

    /// Opt into dragging across individual pills to select on release.
    /// By default only the segmented track supports that gesture. The
    /// scrollable layout always reserves horizontal movement for scrolling.
    pub fn drag_to_select(mut self, enabled: bool) -> Self {
        self.drag_to_select = enabled;
        self
    }

    /// Horizontal travel in points before the indicator follows a pointer.
    /// Defaults to the host's egui `input_options.max_click_dist`.
    pub fn touch_slop(mut self, points: f32) -> Self {
        self.touch_slop = points.is_finite().then_some(points.max(0.));
        self
    }

    /// Use the GlassScrollableTabRow layout. A horizontal drag scrolls the
    /// row, and keyboard navigation reveals the focused destination.
    pub fn scrollable(mut self, enabled: bool) -> Self {
        self.mode = if enabled {
            LayoutMode::Scroll
        } else {
            LayoutMode::Pills
        };
        self
    }

    /// Use the GlassSegmentedTabRow layout, with a 3-point inset and an
    /// indicator whose leading and trailing edges follow separate springs.
    pub fn segmented(mut self, enabled: bool) -> Self {
        self.mode = if enabled {
            LayoutMode::Segmented
        } else {
            LayoutMode::Pills
        };
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height.max(1.));
        self
    }

    pub fn tab_gap(mut self, points: f32) -> Self {
        self.gap = Some(points.max(0.));
        self
    }

    pub fn min_tab_width(mut self, width: f32) -> Self {
        self.min_tab_width = width.max(1.);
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

    fn colors(&self, p: &crate::Colors) -> Colors {
        let dynamic = self.dynamic.unwrap_or_else(|| p.is_dynamic());
        let tone = if dynamic {
            p.on_surface.to_opaque()
        } else if p.dark {
            Color32::WHITE
        } else {
            Color32::BLACK
        };
        let segmented = self.mode == LayoutMode::Segmented;
        let rest = if p.dark {
            p.surface
                .blend(tone.gamma_multiply(if segmented { 0.133 } else { 0.067 }))
        } else if dynamic {
            p.surface_container
        } else {
            Color32::WHITE
        };
        if segmented {
            Colors {
                rest: self.track_color.unwrap_or(rest),
                selected: if dynamic { p.primary.to_opaque() } else { tone },
                ink: p.on_surface,
                selected_ink: if dynamic { p.primary } else { p.on_surface },
            }
        } else if self.neutral {
            Colors {
                rest: p.surface.blend(tone.gamma_multiply(0.06)),
                selected: if dynamic {
                    p.on_surface
                } else {
                    Color32::from_gray(if p.dark { 0xe6 } else { 0x38 })
                },
                ink: p.on_surface,
                selected_ink: if dynamic {
                    p.surface
                } else if p.dark {
                    Color32::BLACK
                } else {
                    Color32::WHITE
                },
            }
        } else {
            Colors {
                rest,
                selected: p.primary,
                ink: p.on_surface_variant_summary,
                selected_ink: if !dynamic && p.dark && p.on_primary == Color32::WHITE {
                    p.on_primary.gamma_multiply(0.8)
                } else {
                    p.on_primary
                },
            }
        }
    }

    fn surface(&self, ui: &Ui, rect: Rect, fill: Color32, ramp: f32, rim: f32, dark: bool) {
        let bounds = if self.shadow {
            rect.expand(SHADOW_PADDING)
        } else {
            rect
        };
        if !ui.is_rect_visible(bounds) {
            return;
        }
        let path = GlassShape::CAPSULE.contour(rect, false);
        if path.len() < 3 {
            return;
        }
        let painter = ui.painter();
        let density = ui.pixels_per_point();
        let shadow = if self.texture.is_some() { ramp } else { 1. };
        if self.shadow && shadow > 0. {
            painter.add(Shape::mesh(
                GlassShadow::FLOAT.hollow_mesh(&path, density, shadow),
            ));
        }
        // The host captures the backdrop at the texture marker. Composite
        // the resting fill afterwards, compensating the texture opacity for
        // that layer even when the caller supplies a translucent track.
        let rest = fill.gamma_multiply(1. - ramp);
        if let Some(texture) = self.texture
            && ramp > 0.
        {
            let opacity = ramp / (1. - rest.a() as f32 / 255.).max(ramp);
            if let Some(mesh) = crate::material::backdrop(painter, &path, texture, opacity) {
                painter.add(Shape::mesh(mesh));
            }
        }
        let edge = egui::lerp(rim..=1., ramp);
        let light = (self.stroke && edge > 0.001).then(|| {
            crate::glass_effect::lighting(
                &path,
                rect,
                density,
                edge,
                Some(EdgeStroke::middle(dark)),
                None,
            )
        });
        if rest.a() > 0 {
            painter.add(Shape::convex_polygon(path, rest, Stroke::NONE));
        }
        if let Some(mesh) = light {
            painter.add(Shape::mesh(mesh));
        }
    }
}

struct Colors {
    rest: Color32,
    selected: Color32,
    ink: Color32,
    selected_ink: Color32,
}

#[test]
fn custom_track_is_only_the_segmented_rows_resting_fill() {
    for dark in [false, true] {
        let scheme = crate::Colors::fixed(dark);
        let track = scheme.on_surface.to_opaque().gamma_multiply(0.06);
        let mut selected = 0;
        let titles = ["A", "B"];
        let default = GlassTabRow::new(&mut selected, &titles)
            .segmented(true)
            .colors(&scheme);
        let custom = GlassTabRow::new(&mut selected, &titles)
            .track_color(track)
            .segmented(true)
            .colors(&scheme);
        assert_eq!(custom.rest, track);
        assert_eq!(track.a(), 15);
        assert_eq!(custom.selected, default.selected);
        assert_eq!(custom.ink, default.ink);
        let pills = GlassTabRow::new(&mut selected, &titles)
            .track_color(track)
            .colors(&scheme);
        assert_eq!(
            pills.rest,
            GlassTabRow::new(&mut selected, &titles)
                .colors(&scheme)
                .rest
        );
    }
}

// Compose forgets remembered values when a row leaves composition. In
// particular, animated gaps and transient tab counts must not accumulate
// gesture owners or colors in egui's persistent animation map.
fn previous_frame<T: Copy + Send + Sync + 'static>(ui: &Ui, id: Id) -> Option<T> {
    ui.memory_mut(|m| m.caches.cache::<FramePublisher<Id, T>>().get(&id).copied())
}

fn publish<T: Copy + Send + Sync + 'static>(ui: &Ui, id: Id, value: T) {
    ui.memory_mut(|m| m.caches.cache::<FramePublisher<Id, T>>().set(id, value));
}

#[derive(Clone, Copy)]
struct Tween<T> {
    from: T,
    to: T,
    start: f64,
}

// Both animateColorAsState and animateFloatAsState restart at the displayed
// value, with the full duration even on a mid-transition reversal.
fn tween<T: Copy + PartialEq + Send + Sync + 'static>(
    ui: &Ui,
    id: Id,
    target: T,
    now: Option<f64>,
    duration: f64,
    interpolate: impl FnOnce(T, T, f32) -> T,
) -> T {
    let Some(now) = now else { return target };
    let (value, moving) = ui.memory_mut(|m| {
        let cache = m.caches.cache::<FramePublisher<Id, Tween<T>>>();
        let settled = Tween {
            from: target,
            to: target,
            start: now,
        };
        let mut t = cache.get(&id).copied().unwrap_or(settled);
        let value = if t.from == t.to || now >= t.start + duration {
            t.from = t.to;
            t.to
        } else {
            let progress = ((now - t.start) / duration).clamp(0., 1.) as f32;
            interpolate(t.from, t.to, progress)
        };
        if t.to != target {
            t = Tween {
                from: value,
                ..settled
            };
        }
        cache.set(id, t);
        (value, t.from != t.to)
    });
    if moving {
        ui.ctx().request_repaint();
    }
    value
}

fn tint(ui: &Ui, id: Id, target: Color32, now: Option<f64>) -> Color32 {
    tween(ui, id, target, now, 0.15, |a, b, t| {
        mix_oklab(a, b, nav_content(t))
    })
}

fn animate(ui: &Ui, id: Id, value: bool, now: Option<f64>) -> f32 {
    tween(ui, id, f32::from(value), now, 0.15, |a, b, t| {
        egui::lerp(a..=b, nav_content(t))
    })
}

fn keyboard(
    ui: &Ui,
    hits: &[Response],
    rtl: bool,
    armed: &mut Option<(usize, Key)>,
    activations: &mut Vec<(usize, usize)>,
) -> Option<usize> {
    let focused = ui.memory(|memory| memory.focused());
    let Some(index) = focused.and_then(|id| hits.iter().position(|h| h.enabled() && h.id == id))
    else {
        *armed = None;
        return None;
    };
    ui.memory_mut(|m| {
        m.set_focus_lock_filter(
            hits[index].id,
            EventFilter {
                horizontal_arrows: true,
                ..Default::default()
            },
        )
    });
    if armed.is_some_and(|(owner, _)| owner != index) {
        *armed = None;
    }
    let mut focus = index;
    let count = hits.len();
    ui.input(|input| {
        for (order, event) in input.events.iter().enumerate() {
            let egui::Event::Key {
                key,
                pressed,
                repeat,
                modifiers,
                ..
            } = *event
            else {
                continue;
            };
            if matches!(key, Key::Enter | Key::Space) {
                if pressed && !repeat {
                    *armed = Some((focus, key));
                } else if !pressed && *armed == Some((focus, key)) {
                    *armed = None;
                    activations.push((order, focus));
                }
                continue;
            }
            if !pressed || modifiers != Modifiers::NONE {
                continue;
            }
            let next = match key {
                Key::ArrowLeft | Key::ArrowRight if (key == Key::ArrowLeft) != rtl => {
                    (focus + count - 1) % count
                }
                Key::ArrowLeft | Key::ArrowRight => (focus + 1) % count,
                Key::Home => 0,
                Key::End => count - 1,
                _ => continue,
            };
            *armed = None;
            focus = next;
            activations.push((order, focus));
        }
    });
    (focus != index).then_some(focus)
}

fn label(ui: &Ui, text: &str, style: TextStyle, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = style.layout_job(ui, text, Color32::PLACEHOLDER, width);
    job.break_on_newline = false;
    // The desktop glyph atlas expects a left-origin run. Center its line
    // box in the tab below, without changing hit or ellipsis bounds.
    if !uses_platform_metrics(ui) {
        job.halign = Align::Center;
    }
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    ui.painter().layout_job(job)
}

// Slots are kept in increasing logical X. Apply placeRelative only at the
// boundary between these coordinates and egui's hit boxes and painter.
#[derive(Clone, Copy)]
struct Track {
    rect: Rect,
    rtl: bool,
}

impl Track {
    fn place(self, rect: Rect) -> Rect {
        if self.rtl {
            rect.translate(vec2((self.rect.center().x - rect.center().x) * 2., 0.))
        } else {
            rect
        }
    }

    fn x(self, x: f32) -> f32 {
        if self.rtl {
            self.rect.right() - x
        } else {
            x - self.rect.left()
        }
    }

    fn delta(self, dx: f32) -> f32 {
        if self.rtl { -dx } else { dx }
    }

    // Row.weight distributes rounding errors one physical pixel at a
    // time. Pointer input and indicator springs retain fractional strides.
    fn weighted(self, rows: &[Rect], index: usize, density: f32) -> Rect {
        let gap = rows
            .get(1)
            .map_or(0., |r| r.left() - rows[0].right())
            .round_to_pixels(density);
        let space = (self.rect.width() - gap * (rows.len() - 1) as f32).max(0.);
        let (left, width) = weighted_slot(space, rows.len() as f32, index, density);
        Rect::from_min_size(
            self.rect.min + vec2(left + gap * index as f32, 0.),
            vec2(width, self.rect.height()),
        )
    }
}

impl Widget for GlassTabRow<'_> {
    fn ui(mut self, ui: &mut Ui) -> Response {
        let n = self.labels.len();
        let width = available_width(ui, self.width);
        if n == 0 || width <= 0. {
            return ui.allocate_response(Vec2::ZERO, Sense::hover());
        }
        let segmented = self.mode == LayoutMode::Segmented;
        let height = platform_dp(
            ui,
            self.height.unwrap_or(if self.neutral && !segmented {
                Self::NEUTRAL_HEIGHT
            } else {
                Self::HEIGHT
            }),
        );
        let (rect, mut response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let rtl = crate::controls::reading_rtl(ui);
        let id = response.id.with(("glass_tabs", self.mode, n, rtl));
        let scroll_id = response.id.with("glass_scroll");
        let outset = if self.shadow { SHADOW_PADDING } else { 0. };
        // A clipped row has fixed layout bounds. Skip the two font measures
        // per caption, nested scroll area and all per-tab hit records when
        // keyboard traversal doesn't need them. Keep the parent's auto IDs
        // and logical scroll distance independent of the viewport.
        if !ui.is_rect_visible(rect.expand(outset))
            && !ui.input(|input| {
                input
                    .events
                    .iter()
                    .any(|e| matches!(e, egui::Event::Key { .. }))
            })
            && !ui.memory(|m| {
                m.focused()
                    .is_some_and(|focus| (0..n).any(|i| focus == id.with(i)))
            })
        {
            if self.mode == LayoutMode::Scroll {
                ui.skip_ahead_auto_ids(1);
                if let Some(distance) = previous_frame::<f32>(ui, scroll_id) {
                    publish(ui, scroll_id, distance);
                }
            }
            response.sense |=
                if segmented || (self.mode != LayoutMode::Scroll && self.drag_to_select) {
                    Sense::click_and_drag()
                } else {
                    Sense::click()
                };
            return response;
        }
        let gap = self.gap.unwrap_or(if segmented { 8. } else { 12. });
        if self.mode == LayoutMode::Scroll {
            let mut child = ui.new_child(
                UiBuilder::new()
                    .max_rect(rect)
                    .layout(Layout::top_down(Align::Min)),
            );
            // Expand the scissor only. Shadow space must not shift either
            // resting endpoint or reduce the amount of visible content.
            let pad = if self.shadow { SHADOW_PADDING } else { 0. };
            child.visuals_mut().clip_rect_margin = pad;
            child.set_clip_rect(ui.clip_rect().intersect(rect.expand2(vec2(pad, 20.))));
            // GlassScrollableTabRow measures an invisible subtitle even on
            // inactive tabs so selecting a tab never pushes its neighbours.
            let styles = TextStyles::of(ui);
            let gap = platform_dp(ui, gap);
            let padding = 2. * platform_dp(ui, SIDE);
            let min_width = platform_dp(ui, self.min_tab_width);
            let mut rows = Vec::with_capacity(n);
            let mut total = 0.;
            for text in self.labels {
                let measure = |style: TextStyle| {
                    style
                        .single_line_width(ui, text)
                        .unwrap_or_else(|| label(ui, text, style, f32::INFINITY).size().x)
                };
                let width =
                    min_width.max(measure(styles.body2).max(measure(styles.subtitle)) + padding);
                if !rows.is_empty() {
                    total += gap;
                }
                rows.push(Rect::from_min_size(pos2(total, 0.), vec2(width, height)));
                total += width;
            }
            let max_scroll = (total - width).max(0.);
            // rememberScrollState stores distance from logical start, even
            // when the viewport, labels or number of tabs change. Clamp it
            // before layout so a wider viewport never paints a blank frame.
            let distance = previous_frame::<f32>(ui, scroll_id)
                .unwrap_or(0.)
                .clamp(0., max_scroll);
            let offset = if rtl { max_scroll - distance } else { distance };
            let scroll = ScrollArea::horizontal()
                .id_salt(scroll_id)
                .horizontal_scroll_offset(offset)
                .min_scrolled_width(0.)
                .auto_shrink([false, false])
                .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden);
            let out = scroll.show(&mut child, |ui| {
                let mut shift = ui.next_widget_position().to_vec2();
                if rtl {
                    shift.x += (width - total).max(0.);
                }
                for row in &mut rows {
                    *row = row.translate(shift);
                }
                ui.allocate_space(vec2(total.max(width), height));
                self.draw(ui, id, rect, &rows, rtl, &mut response);
            });
            // When the content overflows, egui inserts its own focusable
            // drag area before the tabs. Forward Tab into the real controls.
            if ui.is_enabled() && ui.input(|i| i.key_pressed(Key::Tab) && !i.modifiers.shift) {
                ui.memory_mut(|m| {
                    if m.has_focus(out.id.with("area")) {
                        m.request_focus(id.with((*self.selected).min(n - 1)));
                    }
                });
            }
            let offset = out.state.offset.x;
            let distance = if rtl { max_scroll - offset } else { offset };
            publish(ui, scroll_id, distance.clamp(0., max_scroll));
        } else {
            let inset = if segmented {
                3_f32
                    .round_to_pixels(ui.pixels_per_point())
                    .min(width * 0.5)
                    .min(height * 0.5)
            } else {
                0.
            };
            let track = rect.shrink(inset);
            let gap = gap.min(track.width() / (n - 1).max(1) as f32);
            let stride = (track.width() + gap) / n as f32;
            if stride <= gap || track.height() <= 0. {
                return response;
            }
            let rows: Vec<_> = (0..n)
                .map(|i| {
                    Rect::from_min_size(
                        track.min + vec2(i as f32 * stride, 0.),
                        vec2(stride - gap, track.height()),
                    )
                })
                .collect();
            self.draw(ui, id, rect, &rows, rtl, &mut response);
        }
        response.rect = rect;
        response.interact_rect = rect.intersect(ui.clip_rect());
        response
    }
}

#[derive(Default, Clone, Copy)]
struct Gesture {
    drag: Option<Drag>,
    cancelled: bool,
    armed: Option<(usize, Key)>,
    feedback: Option<(usize, bool)>,
    frame: u64,
}

impl Gesture {
    fn pointer(
        &mut self,
        ui: &Ui,
        rows: &[Rect],
        hits: &[Response],
        tabs: &GlassTabRow<'_>,
        track: Track,
        activations: &mut Vec<(usize, usize)>,
    ) {
        let release = ui.input(|i| i.pointer.primary_released());
        let captured = hits.iter().any(|h| h.is_pointer_button_down_on())
            || self.drag.is_some_and(|d| d.long_touch)
                && ui.input(|i| i.pointer.primary_down() && i.any_touches());
        if !captured && !release {
            self.cancelled |= self.drag.take().is_some();
            return;
        }
        let slop = tabs
            .touch_slop
            .unwrap_or_else(|| ui.ctx().options(|o| o.input_options.max_click_dist));
        let to_local = ui
            .ctx()
            .layer_transform_from_global(ui.layer_id())
            .unwrap_or_default();
        let segmented = tabs.mode == LayoutMode::Segmented;
        // A reversal, a release and the next hover can share one frame.
        // Follow only the contact that started the gesture and process its
        // actual events, including the final change carried by Up.
        for (order, (global, phase, contact)) in ui.input(navigation_events) {
            let pos = to_local * global;
            if phase == TouchPhase::Start {
                // egui doesn't assign a drag owner to a complete swipe in
                // one frame. Recheck the original down against our layer.
                let coalesced = release
                    && ui.ctx().layer_id_at(global).is_some_and(|layer| {
                        layer == ui.layer_id()
                            || ui.memory(|m| m.areas().parent_layer(ui.layer_id()) == Some(layer))
                    })
                    && ui.ctx().interaction_snapshot(|s| {
                        s.clicked.is_none_or(|id| hits.iter().any(|h| h.id == id))
                    });
                if self.drag.is_none()
                    && (captured || coalesced)
                    && track.rect.intersect(ui.clip_rect()).contains(pos)
                    && (segmented || hits.iter().any(|h| h.interact_rect.contains(pos)))
                {
                    self.cancelled = false;
                    self.drag = Some(Drag::new(pos, contact, rows, track, slop));
                }
                continue;
            }
            let Some(drag) = &mut self.drag else { continue };
            if phase == TouchPhase::Cancel
                && (contact.is_none() || drag.contact.is_none() || contact == drag.contact)
            {
                self.drag = None;
                self.cancelled = true;
                continue;
            }
            if drag.contact != contact {
                continue;
            }
            let delta = pos - drag.start;
            if !segmented && delta.y.abs() > 8. && delta.y.abs() > delta.x.abs() {
                self.drag = None;
                self.cancelled = true;
                continue;
            }
            drag.update(pos, rows, track, ui.pixels_per_point());
            if phase == TouchPhase::End {
                activations.push((order, drag.preview));
                self.drag = None;
            }
        }
        if release && !ui.input(|i| i.pointer.primary_down()) {
            self.drag = None;
        }
    }
}

type Contact = (egui::TouchDeviceId, egui::TouchId);

#[derive(Clone, Copy)]
struct Drag {
    contact: Option<Contact>,
    long_touch: bool,
    start: Pos2,
    last_x: f32,
    down_x: f32,
    stride: f32,
    grab: f32,
    current: usize,
    preview: usize,
    edges: [f32; 2],
    slop: f32,
    past_slop: bool,
    following: bool,
    forward: bool,
}

fn edges(rect: Rect, track: Rect) -> [f32; 2] {
    [rect.left() - track.left(), rect.right() - track.left()]
}

// egui can assign the closest widget in a gap, and a release still targets
// the original press owner after a scroll. A standalone pill's selectable
// area follows its visible body. Drags on a joined track may leave it.
fn button_bounds(ui: &Ui) -> Rect {
    let local = ui
        .ctx()
        .layer_transform_from_global(ui.layer_id())
        .unwrap_or_default();
    ui.input(|input| {
        let mut bounds = Rect::NOTHING;
        for event in &input.events {
            if let egui::Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                ..
            } = *event
            {
                if pressed {
                    bounds = Rect::NOTHING;
                }
                bounds.extend_with(local * pos);
            }
        }
        bounds
    })
}

impl Drag {
    fn new(start: Pos2, contact: Option<Contact>, rows: &[Rect], track: Track, slop: f32) -> Self {
        let down_x = track.x(start.x);
        let stride = rows
            .get(1)
            .map_or(rows[0].width(), |r| r.left() - rows[0].left());
        let current = ((down_x / stride) as usize).min(rows.len() - 1);
        let edges = edges(rows[current], track.rect);
        Self {
            contact,
            long_touch: false,
            start,
            last_x: start.x,
            down_x,
            stride,
            grab: down_x - edges[0],
            current,
            preview: current,
            edges,
            slop,
            past_slop: false,
            following: false,
            forward: false,
        }
    }

    fn update(&mut self, pos: Pos2, rows: &[Rect], track: Track, density: f32) {
        // Selection uses the down-time geometry, including the last motion
        // reported with Up. Only the moving chip follows a resized track.
        let dx = track.delta(pos.x - self.start.x);
        let next = (((self.down_x + dx) / self.stride) as usize).min(rows.len() - 1);
        let delta = track.delta(pos.x - self.last_x);
        self.past_slop |= dx.abs() >= self.slop;
        if self.past_slop {
            let width = rows[next].width();
            let left = (track.x(pos.x) - self.grab).clamp(0., (track.rect.width() - width).max(0.));
            let right = left + width;
            self.following = next == self.current;
            self.current = next;
            self.forward = delta > 0.;
            let stretch = if self.following {
                (delta.abs() * 4.).min(60. / density)
            } else {
                0.
            };
            self.edges = [
                if delta > 0. && right < track.rect.width() {
                    left - stretch
                } else {
                    left
                },
                if delta < 0. && left > 0. {
                    right + stretch
                } else {
                    right
                },
            ];
        }
        self.preview = next;
        self.last_x = pos.x;
    }
}

impl GlassTabRow<'_> {
    fn draw(
        &mut self,
        ui: &mut Ui,
        id: Id,
        rect: Rect,
        rows: &[Rect],
        rtl: bool,
        response: &mut Response,
    ) {
        let count = rows.len();
        let track = Track {
            rect: rows[0].union(rows[count - 1]),
            rtl,
        };
        let segmented = self.mode == LayoutMode::Segmented;
        let scroll = self.mode == LayoutMode::Scroll;
        let draggable = segmented || (!scroll && self.drag_to_select);
        // The backing selection may still refer to a temporarily removed
        // destination. Only a real activation can replace that value.
        let mut activations = Vec::new();
        let frame = ui.ctx().cumulative_frame_nr();
        let gesture_id = id.with((draggable, self.gap.map(f32::to_bits)));
        let previous = previous_frame::<Gesture>(ui, gesture_id);
        let fresh = previous.is_none_or(|g| g.frame != frame);
        let mut gesture = previous.unwrap_or_default();
        let (press, release, cancel, key_down) = ui.input(|input| {
            (
                input.pointer.primary_pressed(),
                input.pointer.primary_released(),
                input.key_pressed(Key::Escape)
                    || !input.focused
                    || input.pointer.primary_down() && !input.pointer.has_pointer()
                    || input.events.iter().any(|e| {
                        matches!(e, egui::Event::WindowFocused(false))
                            || (!draggable
                                && matches!(
                                    e,
                                    egui::Event::Touch {
                                        phase: TouchPhase::Cancel,
                                        ..
                                    }
                                ))
                    }),
                input.key_pressed(Key::Enter) || input.key_pressed(Key::Space),
            )
        });
        let cancel =
            cancel || !ui.is_enabled() || !ui.memory(|m| m.allows_interaction(ui.layer_id()));
        if press && fresh {
            gesture.cancelled = false;
        } else if previous.is_none() {
            // A pill returning from outside the viewport cannot claim the
            // release of a press from its previous appearance.
            gesture.cancelled = true;
        }
        if !ui.is_rect_visible(rect) {
            // Focused controls still participate in keyboard traversal. A
            // captured pointer cannot commit a completely hidden preview.
            gesture.cancelled = true;
            gesture.drag = None;
        }
        let buttons = (!draggable && fresh && (press || release)).then(|| button_bounds(ui));
        let paint_clip = ui.clip_rect();
        if scroll {
            // The viewport's shadow outsets are paint-only.
            ui.shrink_clip_rect(rect);
        }
        let mut hits = Vec::with_capacity(count);
        for (i, &row) in rows.iter().enumerate() {
            let mut area = if segmented || scroll {
                row
            } else {
                track.weighted(rows, i, ui.pixels_per_point())
            };
            if segmented && i + 1 < count {
                area.max.x = rows[i + 1].left();
            }
            let sense = if draggable {
                Sense::click_and_drag()
            } else {
                Sense::click()
            };
            let mut hit = ui.interact(track.place(area), id.with(i), sense);
            if hit
                .hover_pos()
                .is_some_and(|pos| !hit.interact_rect.contains(pos))
            {
                hit.flags.remove(Flags::HOVERED);
            }
            hit = hit.on_hover_cursor(CursorIcon::PointingHand);
            if let Some(bounds) = buttons
                && (hit.is_pointer_button_down_on() || hit.clicked_by(egui::PointerButton::Primary))
                && !hit.interact_rect.contains_rect(bounds)
            {
                gesture.cancelled = true;
            }
            if let Some(drag) = &mut gesture.drag
                && hit.long_touched()
                && drag.contact.is_some()
            {
                // egui ordinarily releases the pointer for a context menu.
                drag.long_touch = true;
                hit.flags.remove(Flags::LONG_TOUCHED);
            }
            if key_down || cancel {
                hit.flags.remove(Flags::FAKE_PRIMARY_CLICKED);
            }
            // Semantic clicks bypass pointer handling. Drags use the actual
            // release slot, even when egui still considers it a tap.
            if fresh && !cancel && hit.clicked() && (!release || (!draggable && !gesture.cancelled))
            {
                activations.push((usize::MAX, i));
            }
            hits.push(hit);
        }
        if scroll {
            ui.set_clip_rect(paint_clip);
        }
        if cancel {
            gesture.cancelled = true;
            gesture.drag = None;
            gesture.armed = None;
        } else if fresh {
            if let Some(next) = keyboard(ui, &hits, rtl, &mut gesture.armed, &mut activations) {
                hits[next].request_focus();
                if scroll {
                    ui.scroll_to_rect(track.place(rows[next]), Some(Align::Center));
                }
            }
            if draggable {
                gesture.pointer(ui, rows, &hits, self, track, &mut activations);
            }
            if ui.memory(|m| {
                m.focused()
                    .is_some_and(|id| hits.iter().any(|h| h.id == id))
            }) {
                ui.input_mut(|input| {
                    input.events.retain(|e| {
                        !matches!(
                            e,
                            egui::Event::Key {
                                key: Key::Enter | Key::Space,
                                ..
                            } | egui::Event::Key {
                                key: Key::Home | Key::End | Key::ArrowLeft | Key::ArrowRight,
                                modifiers: Modifiers::NONE,
                                pressed: true,
                                ..
                            }
                        )
                    })
                });
            }
        }
        if fresh {
            activations.sort_unstable_by_key(|&(order, _)| order);
            for &(_, index) in &activations {
                if *self.selected != index {
                    *self.selected = index;
                    response.mark_changed();
                    ui.ctx().request_repaint();
                }
                if let Some(select) = &mut self.on_select {
                    select(index);
                }
            }
            gesture.feedback = activations.last().map(|&(_, i)| (i, response.changed()));
        } else if let Some((index, changed)) = gesture.feedback {
            // An extra layout pass must not invoke onSelect again or undo
            // a caller's decision to retain the previous selection.
            activations.push((usize::MAX, index));
            if changed {
                response.mark_changed();
            }
        }
        gesture.frame = frame;
        publish(ui, gesture_id, gesture);
        let selected = (*self.selected).min(count - 1);

        let p = crate::Colors::of(ui);
        let colors = self.colors(&p);
        let enabled = crate::nav::paint_enabled(ui);
        let outset = if self.shadow { SHADOW_PADDING } else { 0. };
        let visible = ui.is_rect_visible(rect.expand(outset));
        let now = (visible && enabled && ui.style().animation_time > 0.)
            .then(|| ui.input(|input| input.time));
        let target = if self.texture.is_some() {
            self.ramp
        } else {
            0.
        };
        let ramp = tween(ui, id.with("material"), target, now, 0.45, |a, b, t| {
            egui::lerp(a..=b, t)
        });
        let ramp = if self.texture.is_some() && ramp > 0.001 {
            ramp
        } else {
            0.
        };
        if segmented && visible {
            self.surface(ui, rect, colors.rest, ramp, 0., p.dark);
            let aim = gesture
                .drag
                .map_or(edges(rows[selected], track.rect), |d| d.edges);
            let mut indicator =
                previous_frame::<Indicator>(ui, id).unwrap_or_else(|| Indicator::new(aim));
            let (chip, press) = indicator.update(
                ui,
                track.rect,
                aim,
                rows[selected],
                gesture.drag,
                now.is_some(),
            );
            if now.is_some() {
                publish(ui, id, indicator);
            }
            let alpha = if p.dark {
                egui::lerp(0.133..=0.26, press)
            } else {
                egui::lerp(0.06..=0.14, press)
            };
            fill_squircle(
                ui.painter(),
                track.place(chip),
                chip.height() / 2.,
                colors.selected.gamma_multiply(alpha),
            );
        }
        let styles = TextStyles::of(ui);
        let text_padding = vec2(
            platform_dp(ui, SIDE),
            if segmented { 0. } else { platform_dp(ui, 6.) },
        );
        for (i, (mut hit, &row)) in hits.into_iter().zip(rows).enumerate() {
            if activations.iter().any(|&(_, index)| i == index) {
                if !hit.clicked() {
                    hit.flags.insert(Flags::FAKE_PRIMARY_CLICKED);
                }
            } else if hit.clicked() {
                hit.flags
                    .remove(Flags::CLICKED | Flags::FAKE_PRIMARY_CLICKED);
            }
            let row = track.place(if scroll {
                row
            } else {
                track.weighted(rows, i, ui.pixels_per_point())
            });
            let active = i == selected;
            hit.widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::SelectableLabel,
                    hit.enabled(),
                    active,
                    self.labels[i],
                )
            });
            // Keep the focus/hit map for keyboard traversal, but a clipped
            // tab should not keep the entire window animating.
            if !visible || !ui.is_rect_visible(row.expand(outset)) {
                *response |= hit;
                continue;
            }
            let motion_id = hit.id.with(self.labels[i]);
            let held = hit.enabled()
                && !gesture.cancelled
                && (gesture.drag.is_some_and(|d| d.preview == i)
                    || (!draggable && hit.is_pointer_button_down_on()));
            let pressed = animate(ui, motion_id.with("press"), held, now);
            if !segmented {
                let rest = if active {
                    Color32::TRANSPARENT
                } else {
                    colors.rest
                };
                let rim = if self.neutral || !self.stroke {
                    0.
                } else {
                    animate(ui, motion_id.with("rim"), !active, now)
                };
                self.surface(ui, row, rest, ramp, rim, p.dark);
                let radius = row.height() / 2.;
                let fill = tint(
                    ui,
                    motion_id.with("fill"),
                    if active {
                        colors.selected
                    } else {
                        Color32::TRANSPARENT
                    },
                    now,
                );
                if fill.a() > 0 {
                    fill_squircle(ui.painter(), row, radius, fill);
                }
                let intensity = if hit.hovered() && hit.enabled() && gesture.drag.is_none() {
                    pressed.max(0.4)
                } else {
                    pressed
                };
                if intensity > 0. {
                    let overlay = if p.dark {
                        Color32::from_white_alpha(41)
                    } else {
                        Color32::from_black_alpha(13)
                    };
                    fill_squircle(ui.painter(), row, radius, overlay.gamma_multiply(intensity));
                }
            }
            let mut ink = tint(
                ui,
                motion_id.with("ink"),
                if active {
                    colors.selected_ink
                } else {
                    colors.ink
                },
                now,
            );
            if segmented {
                ink = ink.gamma_multiply(1. - pressed * 0.4);
            }
            if !enabled {
                ink = Palette::from(p).disabled_text;
            }
            if hit.enabled() && hit.has_focus() && !hit.hovered() {
                outline(
                    ui.painter(),
                    row.shrink(1.),
                    row.height() / 2.,
                    Stroke::new(
                        1.5_f32,
                        if active && !segmented {
                            colors.selected_ink
                        } else {
                            p.primary
                        },
                    ),
                );
            }
            let inner = row.shrink2(text_padding);
            if inner.is_positive() && ui.is_rect_visible(inner) {
                let style = if active {
                    styles.subtitle
                } else {
                    styles.body2
                };
                let text = label(ui, self.labels[i], style, inner.width());
                let h = style.line_height_for(ui);
                let pos = if text.job.halign == Align::Min {
                    let ppp = ui.pixels_per_point();
                    row.min
                        + vec2(
                            centered(row.width() - text.size().x, ppp),
                            centered(row.height() - h, ppp),
                        )
                } else {
                    row.center() - vec2(0., h * 0.5)
                } + style.galley_offset(ui, &text);
                paint_galley(&ui.painter_at(inner), pos, text, ink);
            }
            *response |= hit;
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Spring {
    // Keep subpixel steps until the final paint. Near a wide track's far
    // edge, a 120 Hz step can be smaller than one f32 unit while still
    // outside the settle threshold, causing perpetual repaints.
    value: f64,
    velocity: f64,
}

impl Spring {
    fn at(value: f32) -> Self {
        Self {
            value: f64::from(value),
            velocity: 0.,
        }
    }

    fn advance(&mut self, end: f32, (damping, period): (f64, f64), dt: f32) -> bool {
        let target = f64::from(end);
        let x = self.value - target;
        let v = self.velocity;
        if x == 0. && v == 0. {
            return false;
        }
        let dt = f64::from(dt);
        let omega = std::f64::consts::TAU / period;
        let decay = damping * omega;
        let freq = omega * (1. - damping * damping).sqrt();
        let envelope = (-decay * dt).exp();
        let (sin, cos) = (freq * dt).sin_cos();
        let s = if freq == 0. { dt } else { sin / freq };
        self.value = target + envelope * (x * cos + (v + decay * x) * s);
        self.velocity = envelope * (v * cos - (omega * omega * x + decay * v) * s);
        if (self.value - target).abs() < 0.001 && self.velocity.abs() < omega * 0.001 {
            *self = Self::at(end);
            return false;
        }
        true
    }
}

#[test]
fn wide_indicator_reaches_exact_rest_at_high_refresh_rates() {
    for hz in [60, 120, 144, 240] {
        let dt = 1. / hz as f32;
        for (start, end) in [(256., 2560.), (3840., 2560.), (2560., 256.)] {
            let mut side = Spring::at(start);
            for _ in 0..4 * hz {
                if !side.advance(end, (0.75, 0.5), dt) {
                    break;
                }
            }
            assert_eq!(side.value, f64::from(end), "target {end}, {hz} Hz");
            assert_eq!(side.velocity, 0.);
            assert!(!side.advance(end, (0.75, 0.5), dt));
        }
    }
}

#[derive(Clone, Copy)]
struct Indicator {
    sides: [Spring; 2],
    target: [f32; 2],
    leading: usize,
    following: bool,
    amount: Spring,
    inset: Spring,
    frame: u64,
}

impl Indicator {
    fn new(target: [f32; 2]) -> Self {
        Self {
            sides: target.map(Spring::at),
            target,
            leading: 1,
            following: false,
            amount: Spring::default(),
            inset: Spring::default(),
            frame: u64::MAX,
        }
    }

    fn update(
        &mut self,
        ui: &Ui,
        track: Rect,
        target: [f32; 2],
        selected: Rect,
        drag: Option<Drag>,
        animated: bool,
    ) -> (Rect, f32) {
        let frame = ui.ctx().cumulative_frame_nr();
        let pressed = drag.is_some();
        let amount = f32::from(pressed);
        if self.target != target {
            let forward = drag
                .filter(|d| d.past_slop)
                .map_or(f64::from(target[0]) > self.sides[0].value, |d| d.forward);
            self.leading = usize::from(forward);
            self.following = drag.is_some_and(|d| d.following);
            self.target = target;
        }
        if !animated {
            self.sides = target.map(Spring::at);
            self.inset = Spring::at(amount);
            self.amount = Spring::at(amount);
        } else if self.frame != frame {
            let dt = ui.input(|input| input.stable_dt);
            let mut moving = false;
            for (i, side) in self.sides.iter_mut().enumerate() {
                let spec = if self.following {
                    (1., 0.15)
                } else if i == self.leading {
                    (0.7, 0.4)
                } else {
                    (0.75, 0.5)
                };
                moving |= side.advance(target[i], spec, dt);
            }
            moving |=
                self.amount
                    .advance(amount, if pressed { (1., 0.2) } else { (0.95, 0.35) }, dt);
            moving |=
                self.inset
                    .advance(amount, if pressed { (0.99, 0.15) } else { (0.99, 0.3) }, dt);
            if moving {
                ui.ctx().request_repaint();
            }
        }
        self.frame = frame;
        let [left, right] = if self.sides[0].value < self.sides[1].value {
            self.sides.map(|s| s.value as f32)
        } else {
            edges(selected, track)
        };
        // Round both physical edges before applying the press transform,
        // as navigationIndicatorBounds + placeRelative do in Compose.
        let density = ui.pixels_per_point();
        let pixel = |x: f32| (x * density).round() / density;
        let left = pixel(left.clamp(0., track.width()));
        let right = pixel(right.clamp(0., track.width())).max(left);
        let chip = Rect::from_min_size(
            track.min + vec2(left, 0.),
            vec2(right - left, track.height()),
        );
        let inset = (1. - crate::glass_press_scale(track.height(), 1.))
            * track.height()
            * self.inset.value as f32
            * 0.5;
        // Only scaleX is constrained by a narrow chip. ScaleY is always
        // the press scale of the full track height.
        let chip = chip.shrink2(vec2(inset.clamp(0., chip.width() * 0.5), inset));
        (chip, self.amount.value.clamp(0., 1.) as f32)
    }
}
