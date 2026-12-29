// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Apache-2.0 ArrowPreference, SliderPreference,
// DropdownArrowEndAction and GlassDropdownPreference.

use super::EndActionColors;
use crate::{
    Symbol, Text, TextOverflow,
    surfaces::PreferenceAction,
    typography::{TextStyles, uses_platform_metrics},
};
use egui::{Align, Color32, Direction, Rect, Sense, Shape, Ui, Vec2, vec2};

/// The glass popup follows the entire selected value, including the gap
/// and the arrow's layout box. The larger unbounded artwork is not an anchor.
pub(crate) fn dropdown(ui: &mut Ui, value: &str) -> Rect {
    group(ui, Some(Symbol::CallOutMenu), value, None, None, |_| ()).0
}

pub(crate) fn dropdown_arrow(ui: &mut Ui, tint: Color32) -> egui::Response {
    let dp = |v| crate::typography::platform_dp(ui, v);
    let size = vec2(dp(10.).min(ui.available_width()), dp(16.));
    let (id, space) = ui.allocate_space(size);
    let mut slot = ui.layout().align_size_within_rect(size, space);
    let platform = uses_platform_metrics(ui);
    if platform && ui.layout().is_horizontal() && ui.layout().vertical_align() == Align::Min {
        slot = center_in_row(slot, ui.min_rect(), ui.pixels_per_point());
    }
    paint_arrow(ui, Symbol::CallOutMenu, slot, || tint, false, platform);
    ui.interact(slot, id, Sense::hover())
}

fn center_in_row(slot: Rect, row: Rect, density: f32) -> Rect {
    // RowScope.align(CenterVertically) rounds half-pixel ties up.
    let slack = ((row.height() - slot.height()) * density).round();
    let top = row.top() + (0.5 * slack).round() / density;
    slot.translate(vec2(0., top - slot.top()))
}

pub(super) fn preference<R>(
    ui: &mut Ui,
    arrow: bool,
    value: Option<&str>,
    colors: Option<EndActionColors>,
    before_value: Option<PreferenceAction<'_>>,
    after_value: impl FnOnce(&mut Ui) -> R,
) -> R {
    group(
        ui,
        arrow.then_some(Symbol::Next),
        value.unwrap_or(""),
        colors,
        before_value,
        after_value,
    )
    .1
}

// Center the custom Row beside the chevron without limiting text to the
// icon's 16dp box. Only the placement is cached, never the action or its size.
pub(super) fn custom(ui: &mut Ui, center: bool, action: PreferenceAction<'_>) {
    if ui.layout().vertical_align() != Align::Min {
        action(ui);
        return;
    }
    let id = ui.next_auto_id().with("chevron.action");
    let offset = if center {
        ui.data(|d| d.get_temp::<f32>(id)).unwrap_or_default()
    } else {
        0.
    };
    let shift = vec2(0., offset);
    let bounds = ui.available_rect_before_wrap().translate(shift);
    // Keep the same child identity when the optional slider arrow comes and goes.
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(bounds));
    action(&mut child);
    let rect = child.min_rect().translate(-shift);
    if center {
        let density = ui.pixels_per_point();
        let next = (center_in_row(rect, ui.min_rect(), density).top() - rect.top()).max(0.);
        if (next - offset).abs() * density >= 0.5 {
            ui.data_mut(|d| d.insert_temp(id, next));
            ui.ctx().request_discard("Miuix chevron action placement");
        }
    }
    ui.advance_cursor_after_rect(rect);
}

// End slots are packed from the outer edge towards the title. Reserve the
// fixed icon first. The value and custom actions may be taller than its slot,
// so paint the two built-in elements after measuring the whole row.
fn group<R>(
    ui: &mut Ui,
    icon: Option<Symbol>,
    value: &str,
    colors: Option<EndActionColors>,
    before_value: Option<PreferenceAction<'_>>,
    after_value: impl FnOnce(&mut Ui) -> R,
) -> (Rect, R) {
    let enabled = crate::nav::paint_enabled(ui);
    let resolve_tint = |ui: &Ui| {
        colors
            .unwrap_or_else(|| EndActionColors::of(ui))
            .resolve(enabled)
    };
    let platform = uses_platform_metrics(ui);
    let density = ui.pixels_per_point();
    let dp = |v: f32| {
        if platform {
            (v * density).round() / density
        } else {
            v
        }
    };
    let rtl = ui
        .stack()
        .iter()
        .find_map(|s| s.tags().get_downcast::<bool>("miuix.reading.rtl").copied())
        .unwrap_or(ui.layout().main_dir == Direction::LeftToRight);
    let dropdown = icon == Some(Symbol::CallOutMenu);
    super::horizontal_gap(ui, dp(8.));
    // Decorative slots participate in layout and consume their usual auto
    // ids, but the preference owns the hit target. Only an actual tooltip
    // needs a separate interaction.
    let arrow = icon.map(|symbol| {
        let size = vec2(dp(10.).min(ui.available_width()), dp(16.));
        let (_, space) = ui.allocate_space(size);
        let slot = ui.layout().align_size_within_rect(size, space);
        (symbol, slot)
    });
    // Toggling the heading's click action must not move keyboard focus
    // between controls in the slider's custom end content.
    if arrow.is_none() {
        ui.skip_ahead_auto_ids(1);
    }
    if let Some(before) = before_value {
        // SliderPreference puts the value and custom actions in a separate
        // Row. Only the gap from that group to the chevron is eight dp.
        super::horizontal_gap(ui, 0.);
        // With a value, both children share the inner Row's top alignment.
        custom(ui, arrow.is_some() && value.is_empty(), before);
    }
    let width = ui.available_width();
    let text = (!value.is_empty() && width > 0.).then(|| {
        let tint = resolve_tint(ui);
        let align = if dropdown != rtl {
            Align::Max
        } else {
            Align::Min
        };
        // Both slider and dropdown preferences override only the font size
        // of Text's main style, retaining its weight and line height.
        let styles = TextStyles::of(ui);
        let text = Text::new(value)
            .style(styles.main)
            .font_size(styles.body2.font_size)
            .color(tint)
            .text_align(align)
            .overflow(TextOverflow::Ellipsis);
        // The slot's initial height only positions the content. Measure all
        // wrapped lines before BasicComponent resolves the actual row height.
        let layout = text.layout(ui, vec2(width, f32::INFINITY));
        let size = vec2(dp(layout.size.x).min(width), dp(layout.size.y));
        let (id, space) = ui.allocate_space(size);
        let rect = ui.layout().align_size_within_rect(size, space);
        (id, rect, layout, tint)
    });
    // Keep custom actions on the same ids when the bound value appears,
    // disappears or is squeezed out. This reserves no visual space.
    if text.is_none() {
        ui.skip_ahead_auto_ids(1);
    }
    let result = after_value(ui);
    let row = ui.min_rect();
    let center = |mut slot: Rect| {
        if platform && ui.layout().vertical_align() == Align::Min {
            slot = center_in_row(slot, row, density);
        } else if ui.layout().vertical_align() != Align::Max {
            // A tall value can grow the row after the icon was allocated.
            // Title-less compact headers also start at their intrinsic height.
            slot = slot.translate(vec2(0., row.center().y - slot.center().y));
        }
        slot
    };
    let mut anchor = Rect::NOTHING;
    if let Some((symbol, slot)) = arrow {
        let slot = center(slot);
        anchor = slot;
        // Long lists often have no trailing value. Resolve an arrow-only
        // theme after culling, but reuse the text ink when it was measured.
        let tint = || text.as_ref().map_or_else(|| resolve_tint(ui), |t| t.3);
        paint_arrow(ui, symbol, slot, tint, rtl && !dropdown, platform);
    }
    if let Some((id, rect, layout, tint)) = text {
        let rect = center(rect);
        // A scrolled-out popup trigger still needs its measured anchor,
        // but the clipped galley can stay out of the display list.
        anchor = anchor.union(rect);
        if ui.is_rect_visible(rect) {
            if layout.has_visual_overflow() {
                ui.interact(rect, id, Sense::hover()).on_hover_text(value);
            }
            crate::typography::paint_galley(
                &ui.painter_at(rect),
                rect.min + layout.offset,
                layout.galley,
                tint,
            );
        }
    }
    (anchor, result)
}

fn paint_arrow(
    ui: &Ui,
    symbol: Symbol,
    slot: Rect,
    tint: impl FnOnce() -> Color32,
    mirror: bool,
    platform: bool,
) {
    if !slot.is_positive() {
        return;
    }
    let frame = vec2(
        if symbol == Symbol::CallOutMenu {
            14.
        } else {
            12.
        },
        32.,
    );
    let rect = if platform {
        fitted_image(
            slot,
            frame,
            symbol.width_ratio(),
            ui.pixels_per_point(),
            mirror,
        )
    } else {
        Rect::from_center_size(slot.center(), frame)
    };
    paint(ui, symbol, rect, tint, mirror);
}

// Compose centers the unbounded Image inside its smaller layout slot, then
// ContentScale.Fit centers the painter using its regular intrinsic ratio.
// These are separate integer offsets. Kotlin rounds half ties toward +∞
// even when the first offset is negative.
fn fitted_image(slot: Rect, frame: Vec2, ratio: f32, scale: f32, mirror: bool) -> Rect {
    let centered = |slack: Vec2| {
        let half = |v: f32| ((v + 1.) * 0.5).floor();
        vec2(half(slack.x), half(slack.y))
    };
    let frame = (frame * scale).round();
    let origin = centered((slot.size() * scale).round() - frame);
    let h = frame.y.min(frame.x / ratio);
    let size = vec2(h * ratio, h).round();
    let mut inset = centered(frame - size);
    if mirror {
        inset.x = frame.x - size.x - inset.x;
    }
    Rect::from_min_size(slot.min + (origin + inset) / scale, size / scale)
}

fn paint(ui: &Ui, symbol: Symbol, rect: Rect, tint: impl FnOnce() -> Color32, mirror: bool) {
    // The Image is allowed to overhang the action's bounds, but never the
    // viewport of the containing preference (including any scrolling clip).
    let viewport = ui
        .stack()
        .tags()
        .get_downcast::<Rect>("miuix.preference.clip")
        .copied()
        .unwrap_or_else(|| ui.clip_rect());
    // Test the actual artwork against its parent clip before locking the
    // graphics list for the RTL transform. The slot itself may be clipped.
    if !viewport.intersects(rect) || !ui.painter().is_visible() {
        return;
    }
    let mut painter = ui.painter().clone();
    painter.set_clip_rect(viewport);
    let layer = ui.layer_id();
    let start = mirror.then(|| ui.ctx().graphics_mut(|g| g.entry(layer).next_idx()));
    symbol.paint_weighted(&painter, rect, tint(), 250.);
    if let Some(index) = start {
        // Mirror just the Next image. Keep the original texture and its
        // native side bearings, as in the Kotlin graphicsLayer transform.
        ui.ctx().graphics_mut(|g| {
            let list = g.entry(layer);
            if index.0 < list.next_idx().0 {
                list.mutate_shape(index, |command| {
                    if let Shape::Mesh(mesh) = &mut command.shape {
                        for vertex in &mut std::sync::Arc::make_mut(mesh).vertices {
                            vertex.uv.x = 1. - vertex.uv.x;
                        }
                    }
                });
            }
        });
    }
}

#[cfg(test)]
mod tests;
