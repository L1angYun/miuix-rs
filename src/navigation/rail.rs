// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

type Header<'a> = dyn FnOnce(&mut Ui) + 'a;

pub(super) struct Options<'a> {
    expanded: bool,
    state: Option<&'a mut bool>,
    min_width: f32,
    expanded_width: f32,
    descriptions: [&'a str; 2],
    header: Option<Box<Header<'a>>>,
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
            .exact_width(self.rail_width(t))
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
            if !animate {
                *spring = rest;
            } else if spring.frame != frame {
                spring.advance(target, dt);
                spring.frame = frame;
            }
            *spring
        });
        if progress.value != target || progress.velocity != 0. {
            ctx.request_repaint();
        }
        progress.value.clamp(0., 1.)
    }

    fn toggle(&mut self, ui: &mut Ui, id: Id, t: f32, rtl: bool) {
        let Some(expanded) = &mut self.state else {
            return;
        };
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.), Sense::hover());
        let center = egui::lerp(self.min_width * 0.5..=40., t).min(row.width() * 0.5);
        let at = pos2(
            if rtl {
                row.right() - center
            } else {
                row.left() + center
            },
            row.center().y,
        );
        let rect = Rect::from_center_size(at, Vec2::splat(56.)).intersect(row);
        let mut hit = ui
            .interact(rect, id.with("expand"), Sense::click())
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
        let color = Palette::of(ui).on_surface_container;
        if hit.enabled() && (pressed || hit.hovered() || hit.has_focus()) {
            ui.painter().circle_filled(
                at,
                28.,
                color.gamma_multiply(if pressed { 0.1 } else { 0.06 }),
            );
        }
        Symbol::Sidebar.paint(
            ui.painter(),
            Rect::from_center_size(at, Vec2::splat(28.)),
            color,
        );
        if hit.clicked() {
            **expanded = !**expanded;
            ui.ctx().request_repaint();
        }
        ui.add_space(RAIL_PADDING);
    }
}

struct RailRow {
    caption: Caption,
    height: f32,
}

impl<const V: bool, const F: bool> Navigation<'_, V, F> {
    fn rail_width(&self, t: f32) -> f32 {
        let min = self.rail.min_width;
        let max = self.rail.expanded_width.max(min);
        let inset = if self.insets.disabled {
            0.
        } else {
            self.insets.start
        };
        self.width
            .unwrap_or(egui::lerp(min..=max, t) + inset + self.divider_size())
    }

    pub(super) fn show_rail(&mut self, ui: &mut Ui) -> Response {
        let t = self.rail.panel_progress.unwrap_or_else(|| {
            self.rail
                .progress(ui.ctx(), ui.next_auto_id(), ui.style().animation_time > 0.)
        });
        let rtl = ui.layout().prefer_right_to_left();
        let width = self.rail_width(t);
        let divider = self.divider_size().min(width);
        let (start, top, bottom) = if self.insets.disabled {
            (0., 0., 0.)
        } else {
            (
                self.insets.start.min(width - divider),
                self.insets.top,
                self.insets.bottom,
            )
        };
        let column_width = (width - divider - start).max(0.);
        let expandable = self.rail.state.is_some() || self.rail.expanded;
        let rows: Vec<_> = self
            .labels
            .iter()
            .enumerate()
            .map(|(index, label)| {
                let inline = if self.has_icon(index) {
                    (column_width - 96.).max(0.)
                } else {
                    column_width
                };
                let max = egui::lerp(column_width..=inline, t);
                let size = egui::lerp(12.0..=16., t) * self.font_scale;
                let caption = Caption::new(ui, label, size, max, false, expandable);
                let h = caption.size().y;
                let height = egui::lerp((64. + h)..=(28. + h.max(28.)), t);
                RailRow { caption, height }
            })
            .collect();

        let content_height: f32 = rows.iter().map(|r| r.height).sum();
        let height = ui.available_height();
        let height = if height.is_finite() && height > 0. {
            height
        } else {
            top + bottom
                + 2. * RAIL_PADDING
                + content_height
                + if self.rail.state.is_some() { 80. } else { 0. }
        };
        let (rect, mut response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let palette = Palette::of(ui);
        ui.painter()
            .rect_filled(rect, 0., self.color.unwrap_or(palette.page_surface));
        consume_background(ui, response.id, rect);
        if self.divider {
            let x = if rtl {
                rect.left()
            } else {
                rect.right() - divider
            };
            ui.painter().rect_filled(
                Rect::from_min_size(pos2(x, rect.top()), vec2(divider, height)),
                0.,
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
        let mut child = ui.new_child(
            UiBuilder::new()
                .id_salt(response.id)
                .max_rect(column)
                .layout(egui::Layout::top_down(Align::Center)),
        );
        child.shrink_clip_rect(column);
        child.spacing_mut().item_spacing = Vec2::ZERO;
        egui::ScrollArea::vertical()
            .id_salt("destinations")
            .auto_shrink([false, false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(&mut child, |ui| {
                ui.add_space(RAIL_PADDING);
                self.rail.toggle(ui, response.id, t, rtl);
                if let Some(header) = self.rail.header.take() {
                    header(ui);
                    ui.add_space(RAIL_PADDING);
                }
                let (area, _) = ui.allocate_exact_size(
                    vec2(column_width, content_height + RAIL_PADDING + bottom),
                    Sense::hover(),
                );
                let mut y = area.top();
                let rects: Vec<_> = rows
                    .iter()
                    .map(|row| {
                        let rect = Rect::from_min_size(
                            pos2(area.left(), y),
                            vec2(column_width, row.height),
                        );
                        y += row.height;
                        rect
                    })
                    .collect();
                for tab in self.tabs(ui, &mut response, &rects) {
                    self.paint_row(ui, &tab, &rows[tab.index], t, rtl);
                }
            });
        response.with_new_rect(rect)
    }

    fn paint_row(&self, ui: &mut Ui, tab: &Tab, row: &RailRow, t: f32, rtl: bool) {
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
        let icon_x = egui::lerp(center..=40., t);
        let icon_y = egui::lerp(30.0..=(row.height * 0.5), t);
        let at = pos2(x(icon_x), cell.top() + icon_y);
        let has_icon = self.has_icon(tab.index);
        let indicator = if has_icon {
            let w = egui::lerp(56.0..=(cell.width() - 24.).max(0.), t);
            let start = egui::lerp((center - 28.)..=12., t);
            Rect::from_center_size(
                pos2(x(start + w * 0.5), at.y),
                vec2(w, egui::lerp(36.0..=56., t)),
            )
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
        let label = if has_icon {
            self.paint_icon(
                ui,
                tab,
                Rect::from_center_size(at, Vec2::splat(28.)),
                p.on_surface_container,
            );
            let size = row.caption.size();
            let left = egui::lerp((center - size.x * 0.5)..=70., t).max(0.);
            let top = egui::lerp(52.0..=((row.height - size.y) * 0.5), t);
            pos2(x(left + size.x * 0.5), cell.top() + top + size.y * 0.5)
        } else {
            cell.center()
        };
        row.caption.paint(&paint, label, p.on_surface_container);
        tab.focus(ui, if expandable { indicator } else { cell });
    }
}
