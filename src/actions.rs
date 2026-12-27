// SPDX-License-Identifier: GPL-3.0-only

//! Miuix-style glyph buttons and adaptive breadcrumb navigation.
//!
//! Buttons use egui's native click sense for pointer, Enter and Space
//! activation. All widgets respect `Ui::add_enabled` and disabled scopes.
//! Glyphs are rendered with the application's configured proportional font.

use crate::{geometry::fill_squircle, motion::spring, theme::Palette};
use egui::{
    Align2, Color32, CursorIcon, FontId, Rect, Response, Sense, StrokeKind, Ui, Vec2, Widget,
    WidgetInfo, WidgetType, pos2, text::LayoutJob, vec2,
};

/// A compact, circular icon button with a default diameter of 40 points.
pub type IconButton<'a> = GlyphButton<'a, false>;

/// An elevated, rounded action button with a default size of 64 points.
pub type FloatingActionButton<'a> = GlyphButton<'a, true>;

/// Shared implementation of the two glyph button variants.
#[must_use = "Add this widget with ui.add(...)"]
pub struct GlyphButton<'a, const FLOATING: bool> {
    glyph: &'a str,
    label: &'a str,
    primary: bool,
    size: f32,
}

impl<'a, const FLOATING: bool> GlyphButton<'a, FLOATING> {
    /// Creates a button with a visible glyph and an accessible name.
    pub fn new(glyph: &'a str, label: &'a str) -> Self {
        Self {
            glyph,
            label,
            primary: false,
            size: if FLOATING { 64.0 } else { 40.0 },
        }
    }

    /// Uses the theme's primary background and contrasting foreground.
    pub fn primary(mut self) -> Self {
        self.primary = true;
        self
    }

    /// Sets the outer size in points, including any elevation shadow.
    /// Non-finite values are ignored. Negative sizes collapse to zero.
    pub fn size(mut self, size: f32) -> Self {
        if size.is_finite() {
            self.size = size.max(0.0);
        }
        self
    }
}

fn fitted_edge(size: f32, available: Vec2) -> f32 {
    size.min(available.x).min(available.y).max(0.0)
}

/// Paints a bounded interaction layer and returns the animated face.
fn button_face(
    ui: &Ui,
    response: &Response,
    rect: Rect,
    radius: f32,
    background: Color32,
    foreground: Color32,
) -> Rect {
    let target = if !response.enabled() {
        0.0
    } else if response.is_pointer_button_down_on() || response.clicked() {
        1.0
    } else if response.hovered() || response.has_focus() {
        0.45
    } else {
        0.0
    };
    let motion = spring(ui, response.id.with("emphasis"), target);
    let strength = if response.enabled() {
        motion.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let edge = rect.width().min(rect.height());
    let face = rect.shrink(edge * 0.035 * strength);
    let radius = radius.min(face.width().min(face.height()) * 0.5);
    let painter = ui.painter().with_clip_rect(rect);

    if background != Color32::TRANSPARENT {
        fill_squircle(&painter, face, radius, background);
    }
    if strength > 0.0 {
        fill_squircle(
            &painter,
            face,
            radius,
            foreground.gamma_multiply(0.13 * strength),
        );
    }
    if response.enabled() && response.has_focus() && edge > 6.0 {
        painter.rect_stroke(
            face.shrink(1.5),
            (radius - 1.5).max(0.0),
            (1.5, foreground),
            StrokeKind::Inside,
        );
    }
    face
}

impl<const FLOATING: bool> Widget for GlyphButton<'_, FLOATING> {
    fn ui(self, ui: &mut Ui) -> Response {
        let side = fitted_edge(self.size, ui.available_size());
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
        response.widget_info(|| {
            WidgetInfo::labeled(WidgetType::Button, response.enabled(), self.label)
        });

        if side >= 4.0 && ui.is_rect_visible(rect) {
            let p = Palette::of(ui);
            let (bg, fg) = if !response.enabled() {
                (p.disabled, p.disabled_text)
            } else if self.primary {
                (p.primary, p.on_primary)
            } else if FLOATING {
                (p.surface, p.on_surface)
            } else {
                (p.secondary_variant, p.on_surface)
            };
            let margin = if FLOATING { side * 0.07 } else { 0.0 };
            let body = rect.shrink(margin);
            let radius = body.width() * if FLOATING { 0.30 } else { 0.50 };

            if FLOATING && response.enabled() {
                let painter = ui.painter().with_clip_rect(rect);
                for (spread, alpha) in [(0.55, 10), (0.22, 16)] {
                    let shadow = body
                        .translate(vec2(0.0, margin * 0.4))
                        .expand(margin * spread);
                    let color = Color32::from_black_alpha(if p.dark { alpha * 2 } else { alpha });
                    fill_squircle(&painter, shadow, radius + margin * spread, color);
                }
            }

            let face = button_face(ui, &response, body, radius, bg, fg);
            ui.painter().with_clip_rect(face).text(
                face.center(),
                Align2::CENTER_CENTER,
                self.glyph,
                FontId::proportional(face.width() * if FLOATING { 0.46 } else { 0.52 }),
                fg,
            );
        }
        response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(self.label)
    }
}

const SEPARATOR: f32 = 14.0;
const MORE: f32 = 36.0;

/// Returns the first visible path index and the required bounded width.
/// A collapsed prefix occupies one overflow button.
fn fit_path(widths: &[f32], limit: f32) -> (usize, f32) {
    let full = widths.iter().sum::<f32>() + SEPARATOR * widths.len().saturating_sub(1) as f32;
    if widths.len() < 2 || full <= limit {
        return (0, full.min(limit));
    }

    let mut first = widths.len() - 1;
    let mut used = MORE + SEPARATOR + widths[first];
    while first > 1 && used + SEPARATOR + widths[first - 1] <= limit {
        first -= 1;
        used += SEPARATOR + widths[first];
    }
    (first, used.min(limit))
}

/// A single-line breadcrumb trail with an overflow menu for hidden ancestors.
///
/// Clicking an ancestor writes its original zero-based index into `request`.
/// The current location is informational. An idle frame preserves `request`.
#[must_use = "Add this widget with ui.add(...)"]
pub struct BreadcrumbBar<'a> {
    path: &'a [&'a str],
    request: &'a mut Option<usize>,
}

impl<'a> BreadcrumbBar<'a> {
    /// Creates a trail ordered from the root to the current location.
    pub fn new(path: &'a [&'a str], request: &'a mut Option<usize>) -> Self {
        Self { path, request }
    }
}

impl Widget for BreadcrumbBar<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let available = ui.available_size();
        let height = available.y.clamp(0.0, 36.0);
        if self.path.is_empty() || available.x <= 0.0 || height < 4.0 {
            return ui.allocate_response(Vec2::ZERO, Sense::hover());
        }

        let p = Palette::of(ui);
        let font = FontId::proportional(15.0_f32.min(height * 0.55));
        let widths: Vec<f32> = self
            .path
            .iter()
            .map(|label| {
                let galley =
                    ui.painter()
                        .layout_no_wrap((*label).into(), font.clone(), p.on_surface);
                (galley.size().x.ceil() + 20.0).clamp(36.0, 220.0)
            })
            .collect();
        let (first, width) = fit_path(&widths, available.x);
        let (rect, mut bar) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let painter = ui.painter().with_clip_rect(rect);
        let id = bar.id;
        let gap = SEPARATOR.min(width * 0.2);
        let mut x = rect.left();

        for i in first.saturating_sub(1)..self.path.len() {
            let more = i < first;
            let current = i + 1 == self.path.len();
            let label = if more { "…" } else { self.path[i] };
            let name = if more { "Show ancestors" } else { label };
            let w = if more {
                MORE.min(width * 0.45)
            } else {
                widths[i]
            };
            let w = w.min((rect.right() - x).max(0.0));
            let slot = Rect::from_min_size(pos2(x, rect.top()), vec2(w, height));
            let key = if more { id.with("more") } else { id.with(i) };
            let sense = if current {
                Sense::hover()
            } else {
                Sense::click()
            };
            let mut item = ui.interact(slot, key, sense);
            let kind = if current {
                WidgetType::Label
            } else {
                WidgetType::Button
            };
            item.widget_info(|| WidgetInfo::labeled(kind, item.enabled(), name));

            let ink = if !item.enabled() {
                p.disabled_text
            } else if current {
                p.on_surface
            } else {
                p.foreground_variant
            };
            if !current && w >= 4.0 {
                button_face(ui, &item, slot, 10.0, Color32::TRANSPARENT, ink);
                item = item.on_hover_cursor(CursorIcon::PointingHand);
            }

            let text_width = (w - 20.0_f32.min(w * 0.35)).max(0.0);
            let mut job = LayoutJob::simple(label.into(), font.clone(), ink, text_width);
            job.wrap.max_rows = 1;
            job.wrap.break_anywhere = true;
            job.break_on_newline = false;
            let galley = painter.layout_job(job);
            if more || galley.elided {
                item = item.on_hover_text(name);
            }
            let origin = slot.center() - galley.size() * 0.5;
            painter.with_clip_rect(slot).galley(origin, galley, ink);

            if more && item.enabled() {
                egui::Popup::menu(&item).show(|ui| {
                    ui.set_max_width(280.0);
                    egui::ScrollArea::vertical()
                        .max_height(320.0)
                        .show(ui, |ui| {
                            for (index, &ancestor) in self.path[..first].iter().enumerate() {
                                if ui.add(egui::Button::new(ancestor).truncate()).clicked() {
                                    *self.request = Some(index);
                                    ui.close();
                                }
                            }
                        });
                });
            } else if !current && !more && item.enabled() && item.clicked() {
                *self.request = Some(i);
            }
            bar = bar.union(item);
            x += w;

            if !current {
                let c = pos2(x + gap * 0.5, rect.center().y);
                let d = 3.5_f32.min(gap * 0.3).min(height * 0.25);
                let color = if crate::nav::paint_enabled(ui) {
                    p.foreground_variant
                } else {
                    p.disabled_text
                };
                let tip = c + vec2(d * 0.5, 0.0);
                for dy in [-d, d] {
                    painter.line_segment([c + vec2(-d * 0.5, dy), tip], (1.4, color));
                }
                x += gap;
            }
        }
        bar
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn button_respects_both_available_dimensions() {
        assert_eq!(fitted_edge(64.0, vec2(90.0, 24.0)), 24.0);
        assert_eq!(fitted_edge(40.0, vec2(18.0, 80.0)), 18.0);
        assert_eq!(fitted_edge(40.0, vec2(-2.0, 80.0)), 0.0);
    }

    #[test]
    fn breadcrumbs_preserve_the_longest_fitting_suffix() {
        let widths = [100.0, 60.0, 40.0];
        assert_eq!(fit_path(&widths, 228.0), (0, 228.0));
        assert_eq!(fit_path(&widths, 164.0), (1, 164.0));
        assert_eq!(fit_path(&widths, 163.0), (2, 90.0));
        assert_eq!(fit_path(&widths, 24.0), (2, 24.0));
    }

    #[test]
    fn empty_and_single_paths_never_need_an_overflow_menu() {
        assert_eq!(fit_path(&[], 100.0), (0, 0.0));
        assert_eq!(fit_path(&[180.0], 48.0), (0, 48.0));
    }
}
