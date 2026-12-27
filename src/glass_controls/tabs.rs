// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//
// Adapted from GlassTabRow.kt, GlassMotion.kt and NavigationDragTarget.kt.

use super::{available_width, outline};
use crate::{
    GlassSurface, Palette,
    geometry::fill_squircle,
    glass::nav_content,
    nav::mix_oklab,
    typography::{TextStyle, TextStyles},
};
use egui::{
    Align, Color32, CursorIcon, EventFilter, Id, Key, Layout, Modifiers, Pos2, Rect, Response,
    ScrollArea, Sense, Stroke, TextureId, Ui, UiBuilder, Vec2, Widget, WidgetInfo, WidgetType,
    pos2, scroll_area::ScrollBarVisibility, vec2,
};

const SIDE: f32 = 16.;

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
    mode: LayoutMode,
    neutral: bool,
    drag_to_select: bool,
    touch_slop: Option<f32>,
    dynamic: Option<bool>,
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
            mode: LayoutMode::Pills,
            neutral: false,
            drag_to_select: false,
            touch_slop: None,
            dynamic: None,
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

    /// Blend from the opaque resting colors to the supplied glass material.
    pub fn surface_alpha(mut self, alpha: f32) -> Self {
        self.ramp = alpha.clamp(0., 1.);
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
                rest,
                selected: if dynamic { p.primary } else { tone },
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

    fn surface(&self, ui: &Ui, rect: Rect, fill: Color32, ramp: f32) {
        let radius = rect.height() * 0.5;
        let rest_rim = self.mode != LayoutMode::Segmented && !self.neutral && fill.a() > 0;
        let mut surface = GlassSurface::new()
            .corner_radius(radius)
            .fill(fill)
            .stroke(self.stroke && (ramp > 0. || rest_rim))
            .shadow(self.shadow && (self.texture.is_none() || ramp > 0.));
        if let Some(texture) = self.texture
            && ramp > 0.
        {
            surface = surface.backdrop_texture(texture);
            if fill == Color32::TRANSPARENT {
                surface = surface.surface_alpha(ramp);
            }
        }
        surface.paint(ui, rect);
        if fill.a() > 0 && ramp > 0. && ramp < 1. {
            // Draw after the backdrop marker so the opaque resting fill is
            // never captured as the source for its own blur.
            fill_squircle(ui.painter(), rect, radius, fill.gamma_multiply(1. - ramp));
        }
    }
}

struct Colors {
    rest: Color32,
    selected: Color32,
    ink: Color32,
    selected_ink: Color32,
}

#[derive(Clone, Copy)]
struct Tint {
    from: Color32,
    to: Color32,
    start: f64,
}

// Compose's animateColorAsState restarts its 150 ms tween at the displayed
// colour, including a palette change or a reversal before selection settles.
fn tint(ui: &Ui, id: Id, target: Color32) -> Color32 {
    let now = ui.input(|i| i.time);
    let immediate = ui.style().animation_time <= 0.;
    let (color, moving) = ui.data_mut(|d| {
        let settled = Tint {
            from: target,
            to: target,
            start: now,
        };
        let t = d.get_temp_mut_or(id, settled);
        if immediate {
            *t = settled;
        }
        let progress = ((now - t.start) / 0.15).clamp(0., 1.) as f32;
        let color = mix_oklab(t.from, t.to, nav_content(progress));
        if t.to != target {
            *t = Tint {
                from: color,
                ..settled
            };
        }
        (color, t.from != t.to && now < t.start + 0.15)
    });
    if moving {
        ui.ctx().request_repaint();
    }
    color
}

fn animate(ui: &Ui, id: Id, value: bool) -> f32 {
    let duration = if ui.style().animation_time > 0. {
        0.15
    } else {
        0.
    };
    ui.ctx()
        .animate_bool_with_time_and_easing(id, value, duration, nav_content)
}

fn keyboard(ui: &Ui, hit: &Response, index: usize, count: usize, rtl: bool) -> Option<usize> {
    if !hit.enabled() || !hit.has_focus() {
        return None;
    }
    ui.memory_mut(|m| {
        m.set_focus_lock_filter(
            hit.id,
            EventFilter {
                horizontal_arrows: true,
                ..Default::default()
            },
        )
    });
    ui.input_mut(|input| {
        let (prev, next) = if rtl {
            (Key::ArrowRight, Key::ArrowLeft)
        } else {
            (Key::ArrowLeft, Key::ArrowRight)
        };
        if input.consume_key(Modifiers::NONE, prev) {
            Some((index + count - 1) % count)
        } else if input.consume_key(Modifiers::NONE, next) {
            Some((index + 1) % count)
        } else if input.consume_key(Modifiers::NONE, Key::Home) {
            Some(0)
        } else if input.consume_key(Modifiers::NONE, Key::End) {
            Some(count - 1)
        } else if input.key_released(Key::Enter) || input.key_released(Key::Space) {
            Some(index)
        } else {
            None
        }
    })
}

fn label(ui: &Ui, text: &str, style: TextStyle, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = style.layout_job(ui, text, Color32::PLACEHOLDER, width);
    job.break_on_newline = false;
    job.halign = Align::Center;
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
}

impl Widget for GlassTabRow<'_> {
    fn ui(mut self, ui: &mut Ui) -> Response {
        let n = self.labels.len();
        let width = available_width(ui, self.width);
        if n == 0 || width <= 0. {
            return ui.allocate_response(Vec2::ZERO, Sense::hover());
        }
        let segmented = self.mode == LayoutMode::Segmented;
        let height = self.height.unwrap_or(if self.neutral && !segmented {
            Self::NEUTRAL_HEIGHT
        } else {
            Self::HEIGHT
        });
        let (rect, mut response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let rtl = ui.layout().prefer_right_to_left();
        let id = response.id.with(("glass_tabs", self.mode, n, rtl));
        let gap = self.gap.unwrap_or(if segmented { 8. } else { 12. });
        if self.mode == LayoutMode::Scroll {
            let mut child = ui.new_child(
                UiBuilder::new()
                    .max_rect(rect)
                    .layout(Layout::top_down(Align::Min)),
            );
            child.set_clip_rect(ui.clip_rect().intersect(rect.expand2(vec2(0., 20.))));
            // GlassScrollableTabRow measures an invisible subtitle even on
            // inactive tabs so selecting a tab never pushes its neighbours.
            let styles = TextStyles::default();
            let widths: Vec<_> = self
                .labels
                .iter()
                .map(|text| {
                    let measure = |style| label(ui, text, style, f32::INFINITY).size().x;
                    let width = measure(styles.body2).max(measure(styles.subtitle));
                    self.min_tab_width.max(width + 2. * SIDE)
                })
                .collect();
            let total = widths.iter().sum::<f32>() + (n - 1) as f32 * gap;
            let max_scroll = (total - width).max(0.);
            let mut scroll = ScrollArea::horizontal()
                .id_salt(id)
                .min_scrolled_width(0.)
                .auto_shrink([false, false])
                .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden);
            if rtl {
                // egui stores its physical offset from the left. Anchor a
                // new or resized viewport to the logical start on the right.
                let distance = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(0.);
                scroll = scroll.horizontal_scroll_offset((max_scroll - distance).max(0.));
            }
            let out = scroll.show(&mut child, |ui| {
                let mut rows = Vec::with_capacity(n);
                let start = ui.next_widget_position();
                let mut x = start.x + if rtl { (width - total).max(0.) } else { 0. };
                for w in widths {
                    rows.push(Rect::from_min_size(pos2(x, start.y), vec2(w, height)));
                    x += w + gap;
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
            if rtl {
                ui.data_mut(|d| d.insert_temp(id, (max_scroll - out.state.offset.x).max(0.)));
            }
        } else {
            let inset = if segmented {
                3_f32.min(width * 0.5).min(height * 0.5)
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
    frame: u64,
}

#[derive(Clone, Copy)]
struct Drag {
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

impl Drag {
    fn update(&mut self, pos: Pos2, rows: &[Rect], track: Track, density: f32) {
        // Selection uses the down-time geometry, including the last motion
        // reported with Up. Only the moving chip follows a resized track.
        let dx = track.delta(pos.x - self.start.x);
        let next = (((self.down_x + dx) / self.stride) as usize).min(rows.len() - 1);
        let delta = track.delta(pos.x - self.last_x);
        self.past_slop |= dx.abs() >= self.slop;
        if self.past_slop && delta != 0. {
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
        ui: &Ui,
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
        let mut selected = (*self.selected).min(count - 1);
        let frame = ui.ctx().cumulative_frame_nr();
        let mut gesture = ui
            .data(|d| d.get_temp::<Gesture>(id))
            .filter(|g| frame.wrapping_sub(g.frame) <= 1)
            .unwrap_or_default();
        let (press, down, release, origin, pointer, cancel, key_down) = ui.input(|input| {
            (
                input.pointer.primary_pressed(),
                input.pointer.primary_down(),
                input.pointer.primary_released(),
                input.pointer.press_origin(),
                input.pointer.interact_pos(),
                input.key_pressed(Key::Escape)
                    || !input.focused
                    || input.pointer.primary_down() && !input.pointer.has_pointer()
                    || input.events.iter().any(|e| {
                        matches!(
                            e,
                            egui::Event::Touch {
                                phase: egui::TouchPhase::Cancel,
                                ..
                            }
                        )
                    }),
                input.key_pressed(Key::Enter) || input.key_pressed(Key::Space),
            )
        });
        let cancel = cancel || !ui.memory(|m| m.allows_interaction(ui.layer_id()));
        if press {
            gesture = Gesture::default();
        }
        gesture.frame = frame;
        let mut hits = Vec::with_capacity(count);
        let mut focus = None;
        let mut captured = false;
        for (i, &row) in rows.iter().enumerate() {
            let mut area = row;
            if segmented && i + 1 < count {
                area.max.x = rows[i + 1].left();
            }
            let sense = if draggable {
                Sense::click_and_drag()
            } else {
                Sense::click()
            };
            let hit = ui
                .interact(track.place(area), id.with(i), sense)
                .on_hover_cursor(CursorIcon::PointingHand);
            if hit.enabled() && !cancel {
                if let Some(next) = keyboard(ui, &hit, i, count, rtl) {
                    focus = Some(next);
                } else if hit.clicked() && !key_down && !gesture.cancelled && gesture.drag.is_none()
                {
                    selected = i;
                }
                if draggable && hit.is_pointer_button_down_on() && down {
                    captured = true;
                    if press && let Some(start) = origin {
                        let down_x = track.x(start.x);
                        gesture.drag = Some(Drag {
                            start,
                            last_x: start.x,
                            down_x,
                            stride: rows
                                .get(1)
                                .map_or(row.width(), |r| r.left() - rows[0].left()),
                            grab: down_x - (row.left() - track.rect.left()),
                            current: i,
                            preview: i,
                            edges: edges(row, track.rect),
                            slop: self.touch_slop.unwrap_or_else(|| {
                                ui.ctx().options(|o| o.input_options.max_click_dist)
                            }),
                            past_slop: false,
                            following: false,
                            forward: false,
                        });
                    }
                }
            }
            hits.push(hit);
        }
        if let Some(next) = focus {
            ui.memory_mut(|m| m.request_focus(id.with(next)));
            selected = next;
            if scroll {
                ui.scroll_to_rect(track.place(rows[next]), Some(Align::Center));
            }
        }
        if !ui.is_enabled() || cancel || (!captured && !release) {
            gesture.cancelled |= gesture.drag.take().is_some() || (cancel && down);
        } else if let (Some(mut drag), Some(pos)) = (gesture.drag, pointer) {
            let delta = pos - drag.start;
            // A segmented pointer is cancelled by consumed input, not by
            // incidental vertical movement while the track owns the touch.
            if !segmented && delta.y.abs() > 8. && delta.y.abs() > delta.x.abs() {
                gesture.cancelled = true;
                gesture.drag = None;
            } else {
                drag.update(pos, rows, track, ui.pixels_per_point());
                if release {
                    selected = drag.preview;
                    gesture.drag = None;
                } else {
                    gesture.drag = Some(drag);
                }
            }
        } else if release {
            gesture.drag = None;
        }
        ui.data_mut(|d| d.insert_temp(id, gesture));
        if ui.is_enabled() && *self.selected != selected {
            *self.selected = selected;
            response.mark_changed();
            ui.ctx().request_repaint();
        }

        let p = crate::Colors::of(ui);
        let colors = self.colors(&p);
        let target = if self.texture.is_some() {
            self.ramp
        } else {
            0.
        };
        let ramp = if ui.style().animation_time > 0. {
            ui.ctx()
                .animate_value_with_time(id.with("material"), target, 0.45)
        } else {
            target
        };
        let ramp = if self.texture.is_some() && ramp > 0.001 {
            ramp
        } else {
            0.
        };
        if segmented {
            self.surface(ui, rect, colors.rest, ramp);
            let aim = gesture
                .drag
                .map_or(edges(rows[selected], track.rect), |d| d.edges);
            let mut indicator = ui
                .data(|d| d.get_temp::<Indicator>(id))
                .filter(|state| frame.wrapping_sub(state.frame) <= 1)
                .unwrap_or_else(|| Indicator::new(aim));
            let (chip, press) = indicator.update(ui, track.rect, aim, rows[selected], gesture.drag);
            ui.data_mut(|d| d.insert_temp(id, indicator));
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
        let styles = TextStyles::default();
        for (i, (hit, &row)) in hits.into_iter().zip(rows).enumerate() {
            let row = track.place(row);
            let active = i == selected;
            hit.widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::SelectableLabel,
                    hit.enabled(),
                    active,
                    self.labels[i],
                )
            });
            let held = hit.enabled()
                && !gesture.cancelled
                && (gesture.drag.is_some_and(|d| d.preview == i)
                    || (!draggable && hit.is_pointer_button_down_on()));
            let pressed = animate(ui, hit.id.with("press"), held);
            if !segmented {
                let rest = if active {
                    Color32::TRANSPARENT
                } else {
                    colors.rest
                };
                self.surface(ui, row, rest, ramp);
                let radius = row.height() / 2.;
                let fill = tint(
                    ui,
                    hit.id.with("fill"),
                    if active {
                        colors.selected
                    } else {
                        Color32::TRANSPARENT
                    },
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
                hit.id.with("ink"),
                if active {
                    colors.selected_ink
                } else {
                    colors.ink
                },
            );
            if segmented {
                ink = ink.gamma_multiply(1. - pressed * 0.4);
            }
            if !hit.enabled() {
                ink = Palette::from(p).disabled_text;
            }
            if hit.has_focus() && !hit.hovered() {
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
            let inner = row.shrink2(vec2(SIDE, 0.));
            if inner.is_positive() && ui.is_rect_visible(inner) {
                let style = if active {
                    styles.subtitle
                } else {
                    styles.body2
                };
                let text = label(ui, self.labels[i], style, inner.width());
                let pos = row.center() - vec2(0., style.line_height_points() * 0.5)
                    + style.galley_offset(ui, &text);
                ui.painter_at(inner).galley(pos, text, ink);
            }
            *response |= hit;
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Spring {
    value: f32,
    velocity: f32,
}

impl Spring {
    fn at(value: f32) -> Self {
        Self {
            value,
            velocity: 0.,
        }
    }

    fn advance(&mut self, end: f32, (damping, period): (f32, f32), dt: f32) -> bool {
        let x = self.value - end;
        let v = self.velocity;
        if x == 0. && v == 0. {
            return false;
        }
        let omega = std::f32::consts::TAU / period;
        let decay = damping * omega;
        let freq = omega * (1. - damping * damping).sqrt();
        let envelope = (-decay * dt).exp();
        let (sin, cos) = (freq * dt).sin_cos();
        let s = if freq == 0. { dt } else { sin / freq };
        self.value = end + envelope * (x * cos + (v + decay * x) * s);
        self.velocity = envelope * (v * cos - (omega * omega * x + decay * v) * s);
        if (self.value - end).abs() < 0.001 && self.velocity.abs() < omega * 0.001 {
            *self = Self::at(end);
            return false;
        }
        true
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
    ) -> (Rect, f32) {
        let frame = ui.ctx().cumulative_frame_nr();
        let pressed = drag.is_some();
        let amount = f32::from(pressed);
        if self.target != target {
            let forward = drag
                .filter(|d| d.past_slop)
                .map_or(target[0] > self.sides[0].value, |d| d.forward);
            self.leading = usize::from(forward);
            self.following = drag.is_some_and(|d| d.following);
            self.target = target;
        }
        if ui.style().animation_time <= 0. {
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
            self.sides.map(|s| s.value)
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
        let inset = (track.height() * 0.1).min(10.).min(chip.width()) * self.inset.value * 0.5;
        (chip.shrink(inset), self.amount.value.clamp(0., 1.))
    }
}
