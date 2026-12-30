// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from the Apache-2.0 basic/Button.kt and its TextButton wrapper.
use super::*;
use crate::actions::Indication;
use crate::typography::{TextStyles, platform_dp, uses_platform_metrics};
use egui::{Vec2, emath::GuiRounding, epaint::MarginF32};

#[cfg(test)]
mod tests;

/// Container and inherited content colors for both label and row buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonColors {
    pub color: Color32,
    pub content_color: Color32,
    pub disabled_color: Color32,
    pub disabled_content_color: Color32,
}

impl ButtonColors {
    pub fn of(ui: &Ui) -> Self {
        Self::from_palette(Palette::of(ui))
    }

    fn from_palette(p: Palette) -> Self {
        Self {
            color: p.secondary_variant,
            content_color: p.on_secondary_variant,
            disabled_color: p.disabled_secondary_variant,
            disabled_content_color: p.disabled_on_secondary_variant,
        }
    }

    pub fn primary(ui: &Ui) -> Self {
        let p = Colors::of(ui);
        Self {
            color: p.primary,
            content_color: p.on_primary,
            disabled_color: p.disabled_primary_button,
            disabled_content_color: p.disabled_on_primary_button,
        }
    }
}

/// A regular or primary text action. Use [Self::show] for an icon and label
/// or any custom row. A disabled UI also disables the button and its content.
#[must_use = "add this button with ui.add(...)"]
pub struct Button<'a> {
    label: &'a str,
    primary: bool,
    width: Option<f32>,
    minimum: Vec2,
    padding: MarginF32,
    radius: f32,
    colors: Option<ButtonColors>,
    enabled: bool,
    indication: bool,
    indication_style: Option<crate::MiuixIndication>,
    single_line: bool,
    text_style: Option<TextStyle>,
}

impl<'a> Button<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            primary: false,
            width: None,
            minimum: vec2(58., 40.),
            padding: MarginF32::symmetric(16., 13.),
            radius: 16.,
            colors: None,
            enabled: true,
            indication: true,
            indication_style: None,
            single_line: false,
            text_style: None,
        }
    }

    pub fn min_height(mut self, height: f32) -> Self {
        if height.is_finite() {
            self.minimum.y = height.max(0.);
        }
        self
    }

    /// Minimum intrinsic width. A requested fixed width takes precedence.
    pub fn min_width(mut self, width: f32) -> Self {
        if width.is_finite() {
            self.minimum.x = width.max(0.);
        }
        self
    }

    pub fn corner_radius(mut self, radius: f32) -> Self {
        if radius.is_finite() {
            self.radius = radius.max(0.);
        }
        self
    }

    /// Content padding. Pass a scalar, a symmetric vector or a four-sided
    /// margin. Left and right denote the start and end of the reading order.
    pub fn inside_margin(mut self, margin: impl Into<MarginF32>) -> Self {
        let margin = margin.into();
        if margin.sum().is_finite() {
            self.padding = MarginF32 {
                left: margin.left.max(0.),
                right: margin.right.max(0.),
                top: margin.top.max(0.),
                bottom: margin.bottom.max(0.),
            };
        }
        self
    }

    pub fn primary(mut self) -> Self {
        self.primary = true;
        self
    }

    /// Explicit colors override the regular and primary theme roles.
    pub fn colors(mut self, colors: ButtonColors) -> Self {
        self.colors = Some(colors);
        self
    }

    /// Disable activation and propagate the disabled state into a custom row.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Toggle the hover, press and focus overlay. The focus ring remains.
    pub fn show_indication(mut self, show: bool) -> Self {
        self.indication = show;
        self
    }

    /// Alias for [Self::show_indication] matching the tab row and breadcrumb API.
    pub fn indication(self, enabled: bool) -> Self {
        self.show_indication(enabled)
    }

    /// Override the press, hover and focus tint. Pass `None` to follow the
    /// local theme again. [Self::show_indication] controls visibility even
    /// when a style is supplied.
    pub fn indication_style(mut self, style: impl Into<Option<crate::MiuixIndication>>) -> Self {
        self.indication_style = style.into();
        self
    }

    /// Limit the label to one line. By default it wraps inside the button padding.
    pub fn single_line(mut self, enabled: bool) -> Self {
        self.single_line = enabled;
        self
    }

    /// Requests a fixed width in logical points, including the side padding.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }
}

// Compose places surfaces on integer pixels. egui may re-round a measured
// size on its logical grid, so align only the paint path, never the hit box.
pub(super) fn surface_bounds(rect: Rect, density: f32, platform: bool) -> Rect {
    if platform {
        let aligned = rect.round_to_pixels(density);
        if aligned.is_positive() {
            return aligned;
        }
    }
    rect
}

impl Button<'_> {
    /// Override the theme's button role for the built-in text label.
    /// Content passed to [Self::show] supplies its own typography.
    pub fn text_style(mut self, style: TextStyle) -> Self {
        self.text_style = Some(style);
        self
    }

    /// Draw a custom content row with the constructor label as its
    /// accessible name. Icons and text inherit this button's content color.
    /// The row reserves space for a standard 24pt icon. Raise `min_height`
    /// to give larger icons more space inside the content padding.
    pub fn show<R>(self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        if !self.enabled && ui.is_enabled() {
            // Use the same UI and auto IDs as the enabled row. A new scope
            // here would lose the measured row size on each state change.
            let mut result = None;
            let response = ui.add_enabled(false, |ui: &mut Ui| {
                let row = self.show_row(ui, content);
                result = Some(row.inner);
                row.response
            });
            return InnerResponse {
                response,
                inner: result.unwrap(),
            };
        }
        self.show_row(ui, content)
    }

    fn show_row<R>(mut self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let palette = Palette::of(ui);
        let (bg, ink) = self.resolve_colors(ui, palette);
        let platform = self.resolve_layout(ui);
        let padding = self.padding;
        let key = ui.next_auto_id().with("button.row");
        let row_height = platform_dp(ui, 24.).max(self.minimum.y - padding.sum().y);
        let previous = ui
            .data(|d| d.get_temp::<egui::Vec2>(key))
            .unwrap_or(vec2(0., row_height));
        let width = self.width_for(ui, previous.x + padding.sum().x);
        let available = ui.available_width();
        let limit = width_or(self.width, available).min(available);
        let max_width = if limit.is_finite() {
            limit
        } else {
            ui.clip_rect().width().max(width)
        };
        let room = (max_width - padding.sum().x).max(0.);
        let rtl = crate::controls::reading_rtl(ui);
        let (rect, surface, response) = self.allocate(
            ui,
            width,
            previous.y + padding.sum().y,
            bg,
            platform,
            palette,
        );
        let center = (rect - padding).center();
        let left = if rtl {
            center.x + previous.x * 0.5 - room
        } else {
            center.x - previous.x * 0.5
        };
        // Icon fits its source into the available cross axis. The constraint
        // must stay positive and independent of the previous child's size.
        let bounds = Rect::from_min_size(
            egui::pos2(left, center.y - previous.y * 0.5),
            vec2(room, row_height),
        );
        let layout = if rtl {
            Layout::right_to_left(Align::Center)
        } else {
            Layout::left_to_right(Align::Center)
        };
        let slot = (self.radius > 0. && ui.is_rect_visible(surface))
            .then(|| ui.painter().add(Shape::Noop));
        let mut body = ui.new_child(
            UiBuilder::new()
                .max_rect(bounds)
                .layout(layout)
                .ui_stack_info(crate::text::content_scope()),
        );
        body.shrink_clip_rect(rect);
        body.spacing_mut().item_spacing.x = 0.;
        body.style_mut().interaction.selectable_labels = false;
        body.visuals_mut().override_text_color = Some(ink);
        let inner = content(&mut body);
        let measured = body.min_size().min(vec2(room, f32::INFINITY));
        if (previous - measured).abs().max_elem() * ui.pixels_per_point() >= 0.5 {
            ui.data_mut(|d| d.insert_temp(key, measured));
            ui.ctx().request_discard("Miuix button row placement");
        }
        if let Some(slot) = slot {
            crate::material::clip::surface(
                ui,
                slot,
                surface,
                &Squircle::of(ui).points(surface, self.radius),
            );
        }
        InnerResponse { response, inner }
    }

    // Resolve the consumed builder once. Checking the platform font stack
    // separately for every dimension would lock the font cache each time.
    fn resolve_layout(&mut self, ui: &Ui) -> bool {
        let m = &mut self.padding;
        if m.left != m.right && crate::controls::reading_rtl(ui) {
            std::mem::swap(&mut m.left, &mut m.right);
        }
        let platform = uses_platform_metrics(ui);
        if platform {
            let density = ui.pixels_per_point();
            self.minimum = (self.minimum * density).round() / density;
            for side in [&mut m.left, &mut m.right, &mut m.top, &mut m.bottom] {
                *side = (*side * density).round() / density;
            }
        }
        platform
    }

    fn resolve_colors(&self, ui: &Ui, p: Palette) -> (Color32, Color32) {
        let enabled = self.enabled && crate::nav::paint_enabled(ui);
        // Only the disabled primary role needs a full scheme lookup.
        let colors = match self.colors {
            Some(c) => c,
            None if !self.primary => ButtonColors::from_palette(p),
            None if enabled => return (p.primary, p.on_primary),
            None => ButtonColors::primary(ui),
        };
        if enabled {
            (colors.color, colors.content_color)
        } else {
            (colors.disabled_color, colors.disabled_content_color)
        }
    }

    fn width_for(&self, ui: &Ui, content: f32) -> f32 {
        let natural = content.max(self.minimum.x);
        width_or(self.width, natural).min(ui.available_width().max(1.))
    }

    fn allocate(
        &self,
        ui: &mut Ui,
        width: f32,
        height: f32,
        bg: Color32,
        platform: bool,
        palette: Palette,
    ) -> (Rect, Rect, Response) {
        let h = self.minimum.y.max(height);
        let (rect, mut response) =
            ui.allocate_exact_size(vec2(width, h), crate::actions::icon_button_sense(ui));
        crate::controls::cancel_press(ui, &mut response);
        response.widget_info(|| {
            WidgetInfo::labeled(WidgetType::Button, response.enabled(), self.label)
        });
        let surface = surface_bounds(rect, ui.pixels_per_point(), platform);
        if ui.is_rect_visible(surface) {
            let corners = Squircle::of(ui);
            corners.fill(ui.painter(), surface, self.radius, bg);
            if self.indication {
                let held = response.enabled() && crate::list_popup::present(&response);
                let overlay = Indication::overlay_with_style(
                    ui,
                    &response,
                    held,
                    palette,
                    self.indication_style,
                );
                if overlay.a() > 0 {
                    corners.fill(ui.painter(), surface, self.radius, overlay);
                }
            }
            focus_ring(ui, &response, surface, self.radius);
        }
        if response.enabled() {
            response = response.on_hover_cursor(CursorIcon::PointingHand);
        }
        (rect, surface, response)
    }
}

impl Widget for Button<'_> {
    fn ui(mut self, ui: &mut Ui) -> Response {
        if !self.enabled && ui.is_enabled() {
            return ui.add_enabled(false, self);
        }
        let palette = Palette::of(ui);
        let (bg, fg) = self.resolve_colors(ui, palette);
        let platform = self.resolve_layout(ui);
        let padding = self.padding;
        let style = self.text_style.unwrap_or_else(|| TextStyles::of(ui).button);
        // The compact default uses a separate control face and a 20.5pt
        // line box. Custom roles use Text's font, tracking and line height
        // for both the intrinsic and the constrained measurement.
        let custom = style != TextStyles::default().button;
        let measured = custom || platform;
        // A platform advance is sufficient to choose the width and wrapping.
        // Skip the extra unbounded galley when we already know either answer.
        let fixed_line =
            measured && self.single_line && self.width.is_some_and(|w| w.is_finite() && w > 0.);
        let advance = if platform && !fixed_line {
            style.single_line_width(ui, self.label)
        } else {
            None
        };
        let intrinsic = (!fixed_line && advance.is_none()).then(|| {
            if custom {
                ui.painter()
                    .layout_job(style.layout_job(ui, self.label, fg, f32::INFINITY))
            } else {
                ui.painter()
                    .layout_no_wrap(self.label.to_owned(), style.control_font_id(ui), fg)
            }
        });
        let natural = advance.unwrap_or_else(|| intrinsic.as_ref().map_or(0., |g| g.size().x));
        let width = self.width_for(ui, natural + padding.sum().x);
        let room = (width - padding.sum().x).max(0.);
        // Keep the original 46.5pt compact hit area for single-line buttons.
        let line_height = if measured {
            style.line_height_for(ui)
        } else {
            20.5
        };
        let wrap =
            !self.single_line && room > 0. && (self.label.contains('\n') || natural > room + 0.001);
        let wrapped = wrap.then(|| {
            if measured {
                style.layout_galley(ui, self.label, fg, room)
            } else {
                ui.painter().layout_job(LayoutJob::simple(
                    self.label.to_owned(),
                    style.control_font_id(ui),
                    fg,
                    room,
                ))
            }
        });
        let height = wrapped.as_ref().map_or(line_height, |g| {
            (g.rows.len() as f32 * line_height).max(g.size().y)
        });
        let (rect, _, mut response) =
            self.allocate(ui, width, height + padding.sum().y, bg, platform, palette);
        if !ui.is_rect_visible(rect) {
            return response;
        }
        let center = (rect - padding).center();
        // A label that fits by its native advances may still have an
        // overhanging glyph. Allow it to use the symmetric padding without
        // changing the alignment or the wrap decision.
        let paint_width = if !fixed_line && natural <= room {
            (rect.width() - (padding.left - padding.right).abs()).max(0.)
        } else {
            room
        };
        let paint_height = (rect.height() - (padding.top - padding.bottom).abs()).max(0.);
        let label_rect = Rect::from_center_size(center, vec2(paint_width, paint_height));
        let clipped = if room <= 0. {
            !self.label.is_empty()
        } else if let Some(g) = wrapped {
            let pos = center - g.size() * 0.5;
            let pos = if measured {
                let d = ui.pixels_per_point();
                (pos * d).round() / d + style.galley_offset(ui, &g)
            } else {
                pos
            };
            crate::typography::paint_galley(&ui.painter_at(rect), pos, g, fg);
            false
        } else if measured {
            measured_label(ui, label_rect, self.label, style, fg, advance)
        } else if let Some(intrinsic) = intrinsic
            && !self.label.contains('\n')
            && intrinsic.size().x <= room
        {
            let pos = center - intrinsic.size() * 0.5;
            ui.painter().galley(pos, intrinsic, fg);
            false
        } else {
            line(
                ui,
                label_rect,
                self.label,
                style.control_font_id(ui),
                fg,
                Align2::CENTER_CENTER,
            )
        };
        if clipped {
            response = response.on_hover_text(self.label);
        }
        response
    }
}
