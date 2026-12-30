// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the Apache-2.0 basic/NavigationRail.kt.

use super::*;

type Header<'a> = dyn FnOnce(&mut Ui) + 'a;

/// Expansion endpoints, in the same order as NavigationRailValue in Compose.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NavigationRailValue {
    #[default]
    Collapsed,
    Expanded,
}

/// Declarative expansion target for [NavigationRail]. The shared width
/// and row spring belongs to the widget, so a new rail starts at rest.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NavigationRailState {
    expanded: bool,
}

impl NavigationRailState {
    pub const fn new(initial_value: NavigationRailValue) -> Self {
        Self {
            expanded: matches!(initial_value, NavigationRailValue::Expanded),
        }
    }

    pub const fn current_value(&self) -> NavigationRailValue {
        if self.expanded {
            NavigationRailValue::Expanded
        } else {
            NavigationRailValue::Collapsed
        }
    }

    pub const fn is_expanded(&self) -> bool {
        self.expanded
    }

    pub fn expand(&mut self) {
        self.expanded = true;
    }

    pub fn collapse(&mut self) {
        self.expanded = false;
    }

    pub fn toggle(&mut self) {
        self.expanded = !self.expanded;
    }

    /// Save only the ordinal used by the Compose NavigationRailState saver.
    pub const fn save(&self) -> i32 {
        self.expanded as i32
    }

    /// Unknown ordinals restore a collapsed rail.
    pub const fn restore(ordinal: i32) -> Self {
        Self {
            expanded: ordinal == 1,
        }
    }

    /// Keep a rail's target under a stable key in egui memory. Persistence
    /// across launches requires the host to save and restore that memory.
    ///
    /// ```
    /// use miuix::{NavigationRail, NavigationRailState, NavigationRailValue};
    /// fn sidebar(ctx: &egui::Context, selected: &mut usize) {
    ///     NavigationRailState::remember(ctx, "main", NavigationRailValue::Collapsed, |state| {
    ///         let _ = NavigationRail::new(selected, &["Home", "Library"])
    ///             .state(state)
    ///             .show_side_panel(ctx, "sidebar");
    ///     });
    /// }
    /// ```
    pub fn remember<R>(
        ctx: &egui::Context,
        id: impl Into<Id>,
        initial_value: NavigationRailValue,
        add: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let key = id.into().with("miuix.navigation_rail.state");
        let saved = ctx.data_mut(|d| d.get_persisted::<i32>(key));
        let mut state = saved.map_or_else(|| Self::new(initial_value), Self::restore);
        let result = add(&mut state);
        if saved != Some(state.save()) {
            ctx.data_mut(|d| d.insert_persisted(key, state.save()));
        }
        result
    }
}

pub(super) struct Options<'a> {
    expanded: bool,
    state: Option<&'a mut bool>,
    min_width: f32,
    expanded_width: f32,
    descriptions: [&'a str; 2],
    header: Option<Box<Header<'a>>>,
    scroll_offset: Option<&'a mut f32>,
    panel_progress: Option<f32>,
}

impl Default for Options<'_> {
    fn default() -> Self {
        Self {
            expanded: false,
            state: None,
            min_width: 80.,
            expanded_width: 240.,
            descriptions: ["Expand navigation rail", "Collapse navigation rail"],
            header: None,
            scroll_offset: None,
            panel_progress: None,
        }
    }
}

impl<'a> Navigation<'a, true> {
    /// Static stacked or inline layout with no built-in toggle.
    pub fn expanded(mut self, expanded: bool) -> Self {
        self.rail.expanded = expanded;
        self.rail.state = None;
        self
    }

    /// Bind the sidebar toggle and animate its column, selection and labels.
    pub fn expanded_state(mut self, expanded: &'a mut bool) -> Self {
        self.rail.state = Some(expanded);
        self
    }

    /// Bind the built-in toggle to a caller-owned or remembered rail state.
    pub fn state(self, state: &'a mut NavigationRailState) -> Self {
        self.expanded_state(&mut state.expanded)
    }

    pub fn toggle_descriptions(mut self, expand: &'a str, collapse: &'a str) -> Self {
        self.rail.descriptions = [expand, collapse];
        self
    }

    /// Content between the optional toggle and the destinations. The header
    /// scrolls with the rail and gets 24 points of space below it.
    pub fn header(mut self, add: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.rail.header = Some(Box::new(add));
        self
    }

    /// Bind the vertical scroll position in points. The toggle, header and
    /// destinations scroll together below the fixed status bar inset.
    pub fn scroll_offset(mut self, offset: &'a mut f32) -> Self {
        self.rail.scroll_offset = Some(offset);
        self
    }

    pub fn min_width(mut self, width: f32) -> Self {
        if width.is_finite() && width > 0. {
            self.rail.min_width = width;
        }
        self
    }

    pub fn expanded_width(mut self, width: f32) -> Self {
        if width.is_finite() && width > 0. {
            self.rail.expanded_width = width;
        }
        self
    }

    /// The status bar inset stays fixed while the destinations scroll.
    pub fn top_inset(mut self, inset: f32) -> Self {
        self.insets.top = points(inset);
        self
    }

    /// Reserve the animated width in the desktop window before painting the
    /// central panel. This keeps the rail and the content edge synchronized.
    pub fn show_side_panel(mut self, ctx: &egui::Context, id: impl Into<Id>) -> Response {
        let id = id.into();
        let t = self.rail.progress(ctx, id, ctx.style().animation_time > 0.);
        self.rail.panel_progress = Some(t);
        egui::SidePanel::left(id)
            .frame(egui::Frame::NONE)
            .resizable(false)
            // The rail owns its divider, including when it is hidden.
            .show_separator_line(false)
            .exact_width(self.rail_width(t, Metrics::new(Some(ctx.pixels_per_point()))))
            .show(ctx, |ui| ui.add(self))
            .inner
    }
}

// Exact critically damped Folme spring for RailExpandSpring. Keeping velocity
// on reversal avoids jumps when the user toggles midway through expansion.
#[derive(Clone, Copy)]
struct Spring {
    value: f32,
    velocity: f32,
    frame: u64,
}

impl Spring {
    fn advance(&mut self, target: f32, dt: f32) {
        let w = std::f32::consts::TAU / 0.35;
        let offset = self.value - target;
        let slope = self.velocity + w * offset;
        let decay = (-w * dt).exp();
        self.value = target + (offset + slope * dt) * decay;
        self.velocity = (self.velocity - w * slope * dt) * decay;
        if (self.value - target).abs() < 0.001 && self.velocity.abs() < 0.001 * w {
            self.value = target;
            self.velocity = 0.;
        }
    }
}

impl Options<'_> {
    fn progress(&self, ctx: &egui::Context, id: Id, animate: bool) -> f32 {
        let Some(&expanded) = self.state.as_deref() else {
            return if self.expanded { 1. } else { 0. };
        };
        let target = if expanded { 1. } else { 0. };
        let frame = ctx.cumulative_frame_nr();
        let dt = ctx.input(|input| input.stable_dt);
        let progress = ctx.data_mut(|data| {
            let rest = Spring {
                value: target,
                velocity: 0.,
                frame,
            };
            let spring = data.get_temp_mut_or_insert_with(id.with("rail-expand"), || rest);
            // A removed expandable rail loses its animateFloatAsState.
            // Reentering the layout (including a switch from the static
            // variant) must use the current target on its first frame.
            if !animate || !dt.is_finite() || frame.wrapping_sub(spring.frame) > 1 {
                *spring = rest;
            } else if spring.frame != frame {
                if spring.value != target || spring.velocity != 0. {
                    spring.advance(target, dt);
                }
                spring.frame = frame;
            }
            *spring
        });
        if progress.value != target || progress.velocity != 0. {
            ctx.request_repaint();
        }
        progress.value.clamp(0., 1.)
    }

    fn toggle(&mut self, ui: &mut Ui, id: Id, t: f32, rtl: bool, m: Metrics) {
        let Some(expanded) = &mut self.state else {
            return;
        };
        let button = m.round(56.);
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), button), Sense::hover());
        let center = m.round(egui::lerp((self.min_width - button) * 0.5..=12., t)) + button * 0.5;
        let center = center.min(row.width() * 0.5);
        let at = pos2(
            if rtl {
                row.right() - center
            } else {
                row.left() + center
            },
            row.center().y,
        );
        let rect = Rect::from_center_size(at, Vec2::splat(button)).intersect(row);
        let mut hit = ui
            .interact(
                rect,
                id.with("expand"),
                crate::actions::icon_button_sense(ui),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        let input = interaction::Input::read(ui, hit.id, std::iter::once(&hit));
        let pressed = input.update(ui, &mut hit);
        hit.widget_info(|| {
            WidgetInfo::labeled(
                WidgetType::Button,
                hit.enabled(),
                self.descriptions[**expanded as usize],
            )
        });
        // Keep the scrollable toggle in keyboard order when it is off screen.
        if ui.is_rect_visible(rect) {
            let color = Palette::of(ui).on_surface_container;
            if hit.enabled() && (pressed || hit.hovered() || hit.has_focus()) {
                ui.painter().circle_filled(
                    at,
                    button * 0.5,
                    color.gamma_multiply(if pressed { 0.1 } else { 0.06 }),
                );
            }
            Symbol::Sidebar.paint(
                ui.painter(),
                Rect::from_center_size(at, Vec2::splat(m.icon)),
                color,
            );
        }
        if hit.clicked() {
            **expanded = !**expanded;
            ui.ctx().request_repaint();
        }
        ui.add_space(m.padding);
    }
}

// NavigationRail.kt rounds each dp constraint independently. Its morph
// interpolates those measurements and rounds once per final coordinate.
#[derive(Clone, Copy)]
struct Metrics {
    density: Option<f32>,
    padding: f32,
    margin: f32,
    inset: f32,
    icon: f32,
    gap: f32,
    inline_gap: f32,
}

impl Metrics {
    fn new(density: Option<f32>) -> Self {
        let dp = |v: f32| density.map_or(v, |d| (v * d).round() / d);
        Self {
            density,
            padding: dp(RAIL_PADDING),
            margin: dp(12.),
            inset: dp(14.),
            icon: dp(28.),
            gap: dp(4.),
            inline_gap: dp(16.),
        }
    }

    fn round(self, v: f32) -> f32 {
        self.density.map_or(v, |d| (v * d + 0.5).floor() / d)
    }

    fn row_height(self, label_height: f32, progress: f32) -> f32 {
        let h = self.round(label_height);
        let collapsed = 2. * self.margin + self.icon + 3. * self.gap + h;
        let expanded = 2. * self.inset + h.max(self.icon);
        self.round(egui::lerp(collapsed..=expanded, progress))
    }
}

struct RailRow {
    caption: Caption,
    label_size: Vec2,
    label_start_px: f32,
    layer: Option<LabelLayer>,
    height: f32,
}

struct LabelLayer {
    scale: f32,
    offset: Vec2,
}

// NavigationRailItemLabel measures at the expanded size. A centred layer
// scales that placeable into a second, integer-sized box. The two widths
// can have opposite parity, shifting the ink by half a pixel even when the
// scaled box has the same width as a directly measured small caption.
fn scaled_box(child: Vec2, scale: f32, max_width: f32) -> (Vec2, Vec2) {
    let mut size = (child * scale).round();
    size.x = size.x.min(max_width);
    let inset = (size - child) * 0.5;
    // Kotlin fastRoundToInt rounds a negative half toward positive infinity.
    let shift = (inset + Vec2::splat(0.5)).floor() - inset;
    (size, shift)
}

// NavigationRailItemLabel places the 16sp Text with placeWithLayer(x, y)
// and scales it around the child centre. The Text starts at the left of
// that transformed box. Its advance can be shorter than the measured box.
fn layer_start_px(width: f32, scaled_width: f32, scale: f32) -> f32 {
    let inset = ((scaled_width - width) * 0.5 + 0.5).floor();
    inset + width * (1.0 - scale) * 0.5
}

// NavigationRailItemLabel measures a 16sp child, then scales its layer.
// Keep a fitting run's layout key constant throughout the spring instead
// of shaping and rasterizing a fresh font size for every frame.
fn moving_label(
    ui: &Ui,
    label: &str,
    style: TextStyle,
    max: f32,
    scale: f32,
) -> (Caption, Vec2, LabelLayer) {
    let density = ui.pixels_per_point();
    let limit = (max * density).round();
    let child_limit = (limit / scale).round();
    let intrinsic = style
        .single_line_width(ui, label)
        .map(|w| (w * density).round());
    let constraint = if intrinsic.is_some_and(|w| w <= child_limit) {
        f32::INFINITY
    } else {
        child_limit / density
    };
    let caption = Caption::layout(ui, label, style, constraint, false, true);
    let width = if caption.galley.elided {
        child_limit
    } else {
        intrinsic
            .unwrap_or_else(|| (caption.size().x * density).ceil())
            .min(child_limit)
    };
    let child = vec2(width, (style.line_height_for(ui) * density).round());
    let (size, _) = scaled_box(child, scale, limit);
    let start = vec2(
        layer_start_px(child.x, size.x, scale),
        layer_start_px(child.y, size.y, scale),
    );
    let layer = LabelLayer {
        scale,
        offset: start / density,
    };
    (caption, size / density, layer)
}

fn label_metrics(
    ui: &Ui,
    caption: &mut Caption,
    expanded: TextStyle,
    scale: f32,
    max_width: f32,
) -> (Vec2, f32) {
    let size = caption.size();
    let galley = &caption.galley;
    if scale == 1.0 || !caption.platform || galley.rows.len() != 1 {
        return (size, 0.);
    }
    let density = ui.pixels_per_point();
    let limit = (max_width * density).round();
    let child_limit = (limit / scale).round();
    let width = if galley.elided {
        child_limit
    } else if let Some(width) = expanded.single_line_width(ui, galley.text()) {
        (width * density).round().min(child_limit)
    } else {
        return (size, 0.);
    };
    let child = vec2(width, (expanded.line_height_for(ui) * density).round());
    let (scaled, mut shift) = scaled_box(child, scale, limit);
    // Draw the existing mask at its final scale, preserving the baseline
    // relative to the expanded layer's centre without a second galley.
    if let Some(first) = galley.rows[0].glyphs.first() {
        let baseline = first.pos.y + galley.rows[0].pos.y;
        let full = (baseline + expanded.galley_offset(ui, galley).y) * density - child.y * 0.5;
        let small = (baseline + caption.offset.y - galley.rect.center().y) * density;
        shift.y += full * scale - small;
    }
    caption.offset += shift / density;
    (scaled / density, layer_start_px(child.x, scaled.x, scale))
}

impl RailRow {
    fn paint_label(
        &self,
        painter: &Painter,
        center: egui::Pos2,
        left: Option<f32>,
        color: Color32,
    ) {
        if color == Color32::TRANSPARENT || !painter.clip_rect().is_positive() {
            return;
        }
        if let Some(layer) = &self.layer {
            use egui::emath::{GuiRounding, TSTransform};

            let origin =
                (center - self.label_size * 0.5).round_to_pixels(painter.pixels_per_point());
            let transform = TSTransform::new(
                origin.to_vec2() * (1. - layer.scale) + layer.offset,
                layer.scale,
            );
            let id = painter.layer_id();
            let mut source = painter.clone();
            // Atlas culling must see the clip in the child's coordinates.
            source.set_clip_rect(transform.inverse() * painter.clip_rect());
            let first = painter.ctx().graphics_mut(|g| g.entry(id).next_idx());
            self.paint_caption(
                &source,
                origin + self.caption.galley.rect.center().to_vec2(),
                Some(origin.x),
                color,
            );
            painter.ctx().graphics_mut(|g| {
                let list = g.entry(id);
                list.transform_range(first, list.next_idx(), transform);
            });
        } else {
            self.paint_caption(painter, center, left, color);
        }
    }

    fn paint_caption(
        &self,
        painter: &Painter,
        center: egui::Pos2,
        left: Option<f32>,
        color: Color32,
    ) {
        let caption = &self.caption;
        if caption.platform
            && let Some(left) = left
            && let Some(row) = caption.galley.rows.first()
            && let Some(first) = row.glyphs.first()
        {
            let baseline = center.y - caption.galley.rect.center().y
                + caption.offset.y
                + row.pos.y
                + first.pos.y;
            if crate::typography::mask::platform_layer_title(
                painter,
                &caption.galley,
                pos2(left, baseline),
                color,
                self.label_start_px,
            ) {
                return;
            }
        }
        caption.paint(painter, center, color);
    }
}

impl<const V: bool, const F: bool> Navigation<'_, V, F> {
    fn rail_width(&self, t: f32, m: Metrics) -> f32 {
        let min = self.rail.min_width;
        let max = self.rail.expanded_width.max(min);
        let inset = if self.insets.disabled {
            0.
        } else {
            self.insets.start
        };
        self.width.map_or_else(
            || m.round(egui::lerp(min..=max, t)) + m.round(inset) + m.round(self.divider_size()),
            |width| m.round(width),
        )
    }

    pub(super) fn show_rail(&mut self, ui: &mut Ui) -> Response {
        let t = self.rail.panel_progress.unwrap_or_else(|| {
            self.rail
                .progress(ui.ctx(), ui.next_auto_id(), ui.style().animation_time > 0.)
        });
        let rtl = crate::controls::reading_rtl(ui);
        let desktop =
            self.rail.panel_progress.is_some() || crate::typography::uses_platform_metrics(ui);
        let m = Metrics::new(desktop.then(|| ui.pixels_per_point()));
        let width = self.rail_width(t, m).min(ui.available_width().max(0.));
        let divider = m.round(self.divider_size()).min(width);
        let (start, top, bottom) = if self.insets.disabled {
            (0., 0., 0.)
        } else {
            (
                m.round(self.insets.start).min(width - divider),
                m.round(self.insets.top),
                m.round(self.insets.bottom),
            )
        };
        let column_width = (width - divider - start).max(0.);
        let expandable = self.rail.state.is_some() || self.rail.expanded;
        let expanded_label = TextStyle::new(16. * self.font_scale).medium();
        let label_sp = egui::lerp(12.0..=16., t);
        let label_style = Caption::rail_style(ui, label_sp * self.font_scale);
        let label_scale = if expandable { label_sp / 16.0 } else { 1. };
        let moving = label_style.line_height_em.is_none() && t > 0. && t < 1.;
        let rows: Vec<_> = self
            .labels
            .iter()
            .enumerate()
            .map(|(index, label)| {
                let inline = if self.has_icon(index) {
                    (column_width - 2. * (m.margin + m.inset) - m.icon - m.inline_gap).max(0.)
                } else {
                    column_width
                };
                let max = m.round(egui::lerp(column_width..=inline, t));
                if moving {
                    let (caption, label_size, layer) =
                        moving_label(ui, label, expanded_label, max, label_scale);
                    return RailRow {
                        caption,
                        label_size,
                        label_start_px: 0.,
                        layer: Some(layer),
                        height: m.row_height(label_size.y, t),
                    };
                }
                let mut caption = Caption::layout(ui, label, label_style, max, false, expandable);
                let (label_size, label_start_px) =
                    label_metrics(ui, &mut caption, expanded_label, label_scale, max);
                let height = m.row_height(label_size.y, t);
                RailRow {
                    caption,
                    label_size,
                    label_start_px,
                    layer: None,
                    height,
                }
            })
            .collect();

        let content_height: f32 = rows.iter().map(|r| r.height).sum();
        let height = ui.available_height();
        let height = if height.is_finite() && height > 0. {
            height
        } else {
            top + bottom
                + 2. * m.padding
                + content_height
                + if self.rail.state.is_some() {
                    m.round(56.) + m.padding
                } else {
                    0.
                }
        };
        let (rect, mut response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let palette = Palette::of(ui);
        let visible = ui.is_rect_visible(rect);
        if visible {
            ui.painter()
                .rect_filled(rect, 0., self.color.unwrap_or(palette.page_surface));
        }
        consume_background(ui, response.id, rect);
        if visible && self.divider {
            let x = if rtl {
                rect.left()
            } else {
                rect.right() - divider
            };
            crate::Divider::vertical().paint(
                ui.painter(),
                Rect::from_min_size(pos2(x, rect.top()), vec2(divider, height)),
                palette.divider,
            );
        }
        let column = Rect::from_min_size(
            rect.min + vec2(if rtl { divider } else { start }, top),
            vec2(column_width, (height - top).max(0.)),
        );
        if !column.is_positive() {
            return response;
        }
        // Centering the scroll column must not reset the reading direction
        // used by BadgedBox for the item's trailing edge.
        let mut builder = UiBuilder::new()
            .id_salt(response.id)
            .max_rect(column)
            .layout(egui::Layout::top_down(Align::Center));
        if rtl {
            builder = builder.ui_stack_info(crate::menus::direction_info(true));
        }
        let mut child = ui.new_child(builder);
        child.shrink_clip_rect(column);
        child.spacing_mut().item_spacing = Vec2::ZERO;
        let mut area = egui::ScrollArea::vertical()
            .id_salt("destinations")
            .auto_shrink([false, false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
        if let Some(&offset) = self.rail.scroll_offset.as_deref() {
            area = area.vertical_scroll_offset(points(offset));
        }
        let output = area.show(&mut child, |ui| {
            ui.add_space(m.padding);
            self.rail.toggle(ui, response.id, t, rtl, m);
            if let Some(header) = self.rail.header.take() {
                header(ui);
                ui.add_space(m.padding);
            }
            let (area, _) = ui.allocate_exact_size(
                vec2(column_width, content_height + m.padding + bottom),
                Sense::hover(),
            );
            let mut y = area.top();
            let rects = rows.iter().map(|row| {
                let rect =
                    Rect::from_min_size(pos2(area.left(), y), vec2(column_width, row.height));
                y += row.height;
                rect
            });
            for tab in self.tabs(ui, &mut response, rects) {
                if ui.is_rect_visible(tab.hit.rect) {
                    self.paint_row(ui, &tab, &rows[tab.index], t, rtl, m);
                }
            }
        });
        if let Some(offset) = self.rail.scroll_offset.as_deref_mut() {
            *offset = output.state.offset.y;
        }
        response.with_new_rect(rect)
    }

    fn paint_row(&self, ui: &mut Ui, tab: &Tab, row: &RailRow, t: f32, rtl: bool, m: Metrics) {
        let cell = tab.hit.rect;
        let p = Palette::of(ui);
        let paint = ui.painter_at(cell);
        let x = |offset| {
            if rtl {
                cell.right() - offset
            } else {
                cell.left() + offset
            }
        };
        let expandable = self.rail.state.is_some() || self.rail.expanded;
        let center = if expandable {
            self.rail.min_width.min(cell.width()) * 0.5
        } else {
            cell.width() * 0.5
        };
        let half = m.icon * 0.5;
        let icon_x = m.round(egui::lerp((center - half)..=(m.margin + m.inset), t)) + half;
        let icon_y = m.round(egui::lerp(
            (m.margin + m.gap)..=((row.height - m.icon) * 0.5),
            t,
        )) + half;
        let at = pos2(x(icon_x), cell.top() + icon_y);
        let has_icon = self.has_icon(tab.index);
        let indicator = if has_icon {
            let w = m
                .round(egui::lerp(
                    (m.icon + m.inset * 2.)..=(cell.width() - 2. * m.margin),
                    t,
                ))
                .max(0.);
            let start = m.round(egui::lerp((center - half - m.inset)..=m.margin, t));
            let vpad = m.round(egui::lerp(m.gap..=m.inset, t));
            Rect::from_center_size(pos2(x(start + w * 0.5), at.y), vec2(w, m.icon + 2. * vpad))
        } else {
            cell.shrink2(vec2(12., 12. * (1. - t)))
        };
        if tab.selected {
            fill_squircle(&paint, indicator, 16., p.surface_container_high);
        }
        if tab.hit.enabled() && (tab.pressed || tab.hit.hovered()) {
            let overlay =
                p.on_surface_container
                    .gamma_multiply(if tab.pressed { 0.1 } else { 0.06 });
            if expandable {
                fill_squircle(&paint, indicator, 16., overlay);
            } else {
                paint.rect_filled(cell, 0., overlay);
            }
        }
        let (label, origin) = if has_icon {
            // Only the fixed rail installs badgeBounds inside the item's
            // vertical padding. Expandable items use the entire cell.
            let mut badge_bounds = cell;
            if !expandable {
                badge_bounds.min.y += m.margin;
            }
            self.paint_icon(
                ui,
                tab,
                Rect::from_center_size(at, Vec2::splat(m.icon)),
                p.on_surface_container,
                badge_bounds,
            );
            let mut size = row.label_size;
            if row.caption.platform && (!expandable || t == 1.) {
                size.x = column_width(ui, &row.caption.galley);
            }
            let inline = m.margin + m.inset + m.icon + m.inline_gap;
            let left = m
                .round(egui::lerp((center - size.x * 0.5)..=inline, t))
                .max(0.);
            let stacked = m.margin + m.icon + 3. * m.gap;
            let top = m.round(egui::lerp(stacked..=((row.height - size.y) * 0.5), t));
            let center = pos2(x(left + size.x * 0.5), cell.top() + top + size.y * 0.5);
            // placeRelative mirrors the outer label box. The transform
            // inside it uses physical coordinates in either direction.
            (center, expandable.then_some(center.x - size.x * 0.5))
        } else {
            (cell.center(), None)
        };
        row.paint_label(&paint, label, origin, p.on_surface_container);
        tab.focus(ui, if expandable { indicator } else { cell });
    }
}

#[cfg(test)]
mod state_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layer_start_keeps_the_unrounded_ink_width_at_each_scale() {
        for (width, scale, start) in [
            (51., 1., 0.),
            (51., 0.875, 0.1875),
            (51., 0.75, 0.375),
            (56., 0.75, 0.),
            (86., 0.75, 0.75),
            (55., 0.75, -0.125),
        ] {
            let (size, _) = scaled_box(vec2(width, 27.), scale, 120.);
            assert_eq!(layer_start_px(width, size.x, scale), start);
        }
    }

    fn label_context() -> egui::Context {
        use crate::typography::{FontWeight, set_platform_metrics};
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let family = fonts.families[&egui::FontFamily::Proportional].clone();
        for weight in [FontWeight::Normal, FontWeight::Medium] {
            fonts.families.insert(weight.family(), family.clone());
        }
        ctx.set_fonts(fonts);
        set_platform_metrics(&ctx, true);
        ctx
    }

    #[test]
    fn rail_labels_rasterize_the_fractional_origin_and_share_whole_pixel_translations() {
        use egui::{CentralPanel, Frame, RawInput, Shape};
        let ctx = label_context();
        let mut input = RawInput::default();
        input
            .viewports
            .get_mut(&input.viewport_id)
            .unwrap()
            .native_pixels_per_point = Some(1.25);
        let out = ctx.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let caption =
                    Caption::layout(ui, "Item", Caption::rail_style(ui, 16.), 160., false, true);
                let mut row = RailRow {
                    label_size: caption.size(),
                    caption,
                    label_start_px: 0.,
                    layer: None,
                    height: 56.,
                };
                for (center, left, phase) in [
                    (56., 20., 0.),
                    (56.5, 20., 0.),
                    (56., 20., 0.375),
                    (56., 20., -0.125),
                    (60., 24., 0.375),
                    (56., 20., 0.875),
                    (56., 20., 0.75),
                ] {
                    row.label_start_px = phase;
                    row.paint_label(ui.painter(), pos2(center, 40.), Some(left), Color32::BLACK);
                }
            });
        });
        let masks: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Mesh(mesh) => Some((mesh.texture_id, mesh.calc_bounds(), s.clip_rect)),
                _ => None,
            })
            .collect();
        assert_eq!(masks.len(), 7);
        assert_eq!(masks[0], masks[1]);
        let image = |i: usize| {
            let (_, delta) = out
                .textures_delta
                .set
                .iter()
                .find(|(id, _)| *id == masks[i].0)
                .unwrap();
            &delta.image
        };
        for i in [2, 3, 6] {
            assert_ne!(masks[0].0, masks[i].0);
            assert!(image(0) != image(i));
        }
        for (_, bounds, clip) in &masks {
            assert_eq!(masks[0].2, *clip);
            let origin = bounds.min.to_vec2() * out.pixels_per_point;
            assert!((origin - origin.round()).length() < 1e-4);
        }
        // A negative eighth and seven positive eighths share one raster.
        for (a, b, dx) in [(2, 4, 5.), (3, 5, 1.)] {
            assert_eq!(masks[a].0, masks[b].0);
            let shift = (masks[b].1.min - masks[a].1.min) * out.pixels_per_point;
            assert!((shift - vec2(dx, 0.)).length() < 1e-4);
        }
    }

    #[test]
    fn rtl_mirrors_the_outer_label_without_reversing_the_layer_phase() {
        let ctx = label_context();
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    let caption =
                        Caption::layout(ui, "Item", Caption::rail_style(ui, 12.), 80., false, true);
                    // A 55px child is placed in a 41px box. The spare pixel
                    // changes sides in RTL while the local -1/8px offset stays put.
                    let row = RailRow {
                        caption,
                        label_size: vec2(41., 16.),
                        label_start_px: layer_start_px(55., 41., 0.75),
                        layer: None,
                        height: 80.,
                    };
                    let mut selected = 0;
                    let mut expanded = false;
                    let rail = NavigationRail::new(&mut selected, &["Item"])
                        .expanded_state(&mut expanded)
                        .icon_painter(|_, _, _, _, _| {});
                    for (left, rtl) in [(16., false), (112., true)] {
                        let rect = Rect::from_min_size(pos2(left, 20.), vec2(80., row.height));
                        let tab = Tab {
                            hit: ui.interact(rect, ui.id().with(rtl), Sense::hover()),
                            index: 0,
                            selected: false,
                            pressed: false,
                        };
                        rail.paint_row(ui, &tab, &row, 0., rtl, Metrics::new(Some(1.)));
                    }
                });
        });
        let labels: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Mesh(mesh) => Some((mesh.texture_id, mesh.calc_bounds())),
                _ => None,
            })
            .collect();
        assert_eq!(labels.len(), 2);
        assert_eq!(labels[0].0, labels[1].0);
        assert_eq!(labels[0].1.translate(vec2(95., 0.)), labels[1].1);
    }

    #[test]
    fn all_rail_phases_share_the_existing_title_cache_budget() {
        use crate::typography::mask;
        let ctx = label_context();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                for i in 0..=mask::CACHE_SIZE / 8 {
                    let caption = Caption::layout(
                        ui,
                        &format!("Item {i}"),
                        Caption::rail_style(ui, 12.),
                        100.,
                        false,
                        true,
                    );
                    for phase in 0..8 {
                        assert!(mask::platform_layer_title(
                            ui.painter(),
                            &caption.galley,
                            pos2(20., 60.),
                            Color32::BLACK,
                            phase as f32 / 8.,
                        ));
                    }
                }
            });
        });
        let cache = ctx.data(|d| {
            d.get_temp::<Vec<mask::Mask>>(Id::new(("miuix::platform::labels", false)))
                .unwrap()
        });
        assert_eq!(cache.len(), mask::CACHE_SIZE);
        let bytes: usize = cache.iter().map(|mask| mask.texture.byte_size()).sum();
        assert!(bytes <= mask::CACHE_BYTES);
    }

    #[test]
    fn collapsed_label_uses_the_expanded_line_box_and_centred_child_origin() {
        // An odd difference rounds the negative child inset toward zero.
        for (width, expected_width, shift_x) in [
            (56., 42., 0.),
            (51., 38., 0.5),
            (86., 65., 0.5),
            (78., 59., 0.5),
        ] {
            let (size, shift) = scaled_box(vec2(width, 27.), 0.75, 100.);
            assert_eq!(size, vec2(expected_width, 20.));
            assert_eq!(shift, vec2(shift_x, 0.5));
        }
        let (size, shift) = scaled_box(vec2(72., 21.), 1., 72.);
        assert_eq!(size, vec2(72., 21.));
        assert_eq!(shift, Vec2::ZERO);
    }

    #[test]
    fn row_pitch_counts_the_scaled_label_once_in_each_destination() {
        let grid = Metrics::new(Some(1.25));
        let (label, _) = scaled_box(vec2(51., 27.), 0.75, 100.);
        let collapsed = grid.row_height(label.y / 1.25, 0.);
        // Two outer paddings, icon, two indicator insets, spacing and text.
        assert_eq!(collapsed * 1.25, 15. + 35. + 10. + 5. + 20. + 15.);
        let wide = Metrics::new(Some(1.));
        assert_eq!(wide.row_height(21., 1.), 14. + 28. + 14.);
    }

    #[test]
    fn a_rounded_scaled_width_remains_inside_the_label_constraint() {
        let (size, shift) = scaled_box(vec2(58., 25.), 0.75, 43.);
        assert_eq!(size, vec2(43., 19.));
        assert_eq!(shift, vec2(0.5, 0.));
    }
}
