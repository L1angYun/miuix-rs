// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Common Button.kt container for TextButton and a custom content row.
use super::*;
use crate::typography::{TextStyles, platform_dp, uses_platform_metrics};
use egui::emath::GuiRounding;

#[cfg(test)]
mod tests;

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
    /// to give larger icons more space inside the 13pt vertical padding.
    pub fn show<R>(self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let (bg, ink) = self.colors(ui);
        let key = ui.next_auto_id().with("button.row");
        let row_height =
            platform_dp(ui, 24.).max(platform_dp(ui, self.min_height) - 2. * platform_dp(ui, 13.));
        let previous = ui
            .data(|d| d.get_temp::<egui::Vec2>(key))
            .unwrap_or(vec2(0., row_height));
        let width = self.width_for(ui, previous.x);
        let available = ui.available_width();
        let room =
            (width_or(self.width, available).min(available) - 2. * platform_dp(ui, 16.)).max(0.);
        let rtl = crate::controls::reading_rtl(ui);
        let platform = uses_platform_metrics(ui);
        let (rect, surface, response) = self.allocate(ui, width, previous.y, bg, platform);
        let center = rect.center();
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
        let slot = ui.painter().add(Shape::Noop);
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
        crate::material::clip::surface(ui, slot, surface, &squircle_points(surface, 16.));
        InnerResponse { response, inner }
    }

    fn colors(&self, ui: &Ui) -> (Color32, Color32) {
        let p = Palette::of(ui);
        match (crate::nav::paint_enabled(ui), self.primary) {
            (false, true) => (p.disabled_primary, p.disabled_on_primary_button),
            (false, false) => (
                p.disabled_secondary_variant,
                p.disabled_on_secondary_variant,
            ),
            (true, true) => (p.primary, p.on_primary),
            (true, false) => (p.secondary_variant, p.on_secondary_variant),
        }
    }

    fn width_for(&self, ui: &Ui, content: f32) -> f32 {
        let natural = (content + 2. * platform_dp(ui, 16.)).max(platform_dp(ui, 58.));
        width_or(self.width, natural).min(ui.available_width().max(1.))
    }

    fn allocate(
        &self,
        ui: &mut Ui,
        width: f32,
        height: f32,
        bg: Color32,
        platform: bool,
    ) -> (Rect, Rect, Response) {
        let h = platform_dp(ui, self.min_height).max(height + 2. * platform_dp(ui, 13.));
        let (rect, response) = ui.allocate_exact_size(vec2(width, h), Sense::click());
        response.widget_info(|| {
            WidgetInfo::labeled(WidgetType::Button, response.enabled(), self.label)
        });
        let surface = surface_bounds(rect, ui.pixels_per_point(), platform);
        if ui.is_rect_visible(surface) {
            fill_squircle(ui.painter(), surface, 16., bg);
            paint_feedback(ui, &response, surface, 16.);
            focus_ring(ui, &response, surface, 16.);
        }
        (
            rect,
            surface,
            response.on_hover_cursor(CursorIcon::PointingHand),
        )
    }
}

impl Widget for Button<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let (bg, fg) = self.colors(ui);
        let style = self.text_style.unwrap_or_else(|| TextStyles::of(ui).button);
        // The compact default uses a separate control face and a 20.5pt
        // line box. Custom roles use Text's font, tracking and line height
        // for both the intrinsic and the constrained measurement.
        let custom = style != TextStyles::default().button;
        let platform = uses_platform_metrics(ui);
        let measured = custom || platform;
        let font = style.control_font_id(ui);
        let intrinsic = if custom {
            ui.painter()
                .layout_job(style.layout_job(ui, self.label, fg, f32::INFINITY))
        } else {
            ui.painter()
                .layout_no_wrap(self.label.to_owned(), font.clone(), fg)
        };
        let natural = style
            .single_line_width(ui, self.label)
            .unwrap_or(intrinsic.size().x);
        let width = self.width_for(ui, natural);
        let room = width - 2. * platform_dp(ui, 16.);
        // Keep the original 46.5pt compact hit area for single-line buttons.
        let line_height = if measured {
            style.line_height_for(ui)
        } else {
            20.5
        };
        let wrap =
            !self.single_line && room > 0. && (self.label.contains('\n') || natural > room + 0.001);
        let wrapped = wrap.then(|| {
            let job = if measured {
                style.layout_job(ui, self.label, fg, room)
            } else {
                LayoutJob::simple(self.label.to_owned(), font.clone(), fg, room)
            };
            ui.painter().layout_job(job)
        });
        let height = wrapped.as_ref().map_or(line_height, |g| {
            (g.rows.len() as f32 * line_height).max(g.size().y)
        });
        let (rect, _, mut response) = self.allocate(ui, width, height, bg, platform);
        if !ui.is_rect_visible(rect) {
            return response;
        }
        let clipped = if let Some(g) = wrapped {
            let pos = rect.center() - g.size() * 0.5;
            let pos = if measured {
                let d = ui.pixels_per_point();
                (pos * d).round() / d + style.galley_offset(ui, &g)
            } else {
                pos
            };
            crate::typography::paint_galley(&ui.painter_at(rect), pos, g, fg);
            false
        } else if measured {
            measured_label(ui, rect.shrink2(vec2(4., 0.)), self.label, style, fg)
        } else if !self.label.contains('\n') && intrinsic.size().x <= width - 8. {
            let pos = rect.center() - intrinsic.size() * 0.5;
            ui.painter().galley(pos, intrinsic, fg);
            false
        } else {
            line(
                ui,
                rect.shrink2(vec2(4., 0.)),
                self.label,
                font,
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
