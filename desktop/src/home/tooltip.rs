// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the Apache-2.0 TooltipSection.kt and RichTooltipBox in Tooltip.kt.

use egui::{
    Button, Frame, Layout, Popup, PopupCloseBehavior, Rect, Response, Sense, Ui, Vec2, WidgetInfo,
    WidgetType, emath::RectAlign, vec2,
};
use miuix::{Card, Colors, Surface, Symbol, TooltipBox, typography::TextStyles};

const SIDE: f32 = 40.;
const TITLE: &str = "Rich tooltip";
const BODY: &str = "Rich tooltips show a title, supporting text, and an optional action. \
                    Move onto the tooltip to use the action, or tap outside to dismiss.";

pub(super) fn show(ui: &mut Ui) {
    Card::new().padding(12).show(ui, |ui| {
        let gap = ((ui.available_width() - 2. * SIDE) / 3.).max(0.);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.;
            ui.add_space(gap);
            let edit = icon(ui, Symbol::Edit, "Edit");
            ui.add_space(gap);
            let info = icon(ui, Symbol::Info, TITLE);
            let open = rich_tooltip(ui, &info, &edit);
            TooltipBox::new("Edit").enabled(!open).attach(ui, &edit);
        });
    });
}

fn icon(ui: &mut Ui, symbol: Symbol, text: &str) -> Response {
    let (rect, hit) = ui.allocate_exact_size(Vec2::splat(SIDE), Sense::click());
    hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, hit.enabled(), text));
    let colors = Colors::of(ui);
    if hit.hovered() || hit.has_focus() || hit.is_pointer_button_down_on() {
        let alpha = if hit.is_pointer_button_down_on() {
            0.14
        } else {
            0.08
        };
        ui.painter().circle_filled(
            rect.center(),
            SIDE / 2.,
            colors.on_surface.gamma_multiply(alpha),
        );
    }
    symbol.paint(
        ui.painter(),
        Rect::from_center_size(rect.center(), Vec2::splat(24.)),
        colors.on_surface,
    );
    hit.on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[derive(Clone, Copy, Default)]
struct Trigger {
    frame: u64,
    hovered: bool,
    open: bool,
}

// A persistent tooltip survives leaving the anchor. Only another entry,
// not continued hover after Escape, may reopen it.
fn rich_tooltip(ui: &Ui, info: &Response, edit: &Response) -> bool {
    let ctx = ui.ctx();
    let id = info.id.with("rich-tooltip");
    let frame = ctx.cumulative_frame_nr();
    let mut state = ctx
        .data(|d| d.get_temp::<Trigger>(id))
        .filter(|s| frame.saturating_sub(s.frame) <= 1)
        .unwrap_or_default();
    // On Touch::End egui still associates the synthetic pointer click with
    // this widget, although there are no longer any active touches.
    let (focused, touch) = ctx.input(|i| {
        (
            i.focused,
            i.any_touches()
                || i.events
                    .iter()
                    .any(|e| matches!(e, egui::Event::Touch { .. })),
        )
    });
    let hovered = info.hovered() && !touch;
    if (hovered && !state.hovered) || info.long_touched() || (!touch && info.gained_focus()) {
        state.open = true;
    }
    if !focused
        || !info.enabled()
        || !ui.is_rect_visible(info.rect)
        || (edit.hovered() && !touch)
        || edit.long_touched()
        || (!touch && edit.gained_focus())
    {
        state.open = false;
    }
    state.frame = frame;
    state.hovered = hovered;
    if state.open {
        let width = ctx.screen_rect().width().min(320.);
        Popup::from_response(info)
            .id(id)
            .open_bool(&mut state.open)
            .align(RectAlign::BOTTOM)
            .align_alternatives(&[RectAlign::TOP])
            .gap(8.)
            .width(width)
            .frame(Frame::NONE)
            .close_behavior(if info.contains_pointer() {
                PopupCloseBehavior::IgnoreClicks
            } else {
                PopupCloseBehavior::CloseOnClickOutside
            })
            .show(|ui| content(ui, width));
    }
    ctx.data_mut(|d| d.insert_temp(id, state));
    state.open
}

fn content(ui: &mut Ui, width: f32) {
    let colors = Colors::of(ui);
    let styles = TextStyles::default();
    Surface::new()
        .color(colors.surface_container)
        .corner_radius(16.)
        .shadow_elevation(4.)
        .padding(Vec2::splat(16.))
        .show(ui, |ui| {
            let inner = (width - 32.).max(1.);
            ui.set_width(inner);
            ui.spacing_mut().item_spacing.y = 8.;
            ui.label(
                styles
                    .subtitle
                    .layout_job(ui, TITLE, colors.on_surface_container, inner),
            );
            ui.label(
                styles
                    .body2
                    .layout_job(ui, BODY, colors.on_surface_container_variant, inner),
            );
            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().button_padding = vec2(12., 6.);
                let label = styles
                    .button
                    .layout_job(ui, "Got it", colors.primary, inner);
                if ui
                    .add(
                        Button::new(label)
                            .corner_radius(8)
                            .frame_when_inactive(false),
                    )
                    .clicked()
                {
                    ui.close();
                }
            });
        });
}
