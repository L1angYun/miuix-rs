// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Apache-2.0 basic/SearchBar.kt.

use super::{InputSlot, SearchInput};
use egui::{Align, Id, Layout, Rect, Response, Ui, UiBuilder, Vec2, pos2, vec2};

pub(super) struct FieldLayout {
    pub key: Id,
    pub edit_id: Id,
    pub clear_id: Id,
    pub width: f32,
    pub margin: Vec2,
    pub outside: f32,
    pub rtl: bool,
    pub animate: bool,
    pub interactive: bool,
}

pub(super) struct InputRow {
    pub row: Rect,
    pub field: Rect,
    pub response: Response,
    pub clear: Option<Response>,
    pub submitted: bool,
    pub activated: bool,
}

impl FieldLayout {
    pub fn field_width(&self) -> f32 {
        (self.width - 2. * self.margin.x - self.outside).max(0.)
    }

    pub fn field(&self, row: Rect, height: f32) -> Rect {
        let inset = if self.rtl { self.outside } else { 0. };
        Rect::from_min_size(
            row.min + self.margin + vec2(inset, 0.),
            vec2(self.field_width(), height),
        )
    }

    pub fn custom(&self, ui: &mut Ui, input: InputSlot<'_>, args: SearchInput<'_>) -> InputRow {
        // Measure the actual content as we draw it. A separate sizing pass
        // would run keyboard actions twice and require an FnMut editor.
        let available = ui.available_rect_before_wrap();
        let x = ui
            .layout()
            .horizontal_placement()
            .align_size_within_range(self.width, available.x_range())
            .min;
        let mut row = Rect::from_min_size(
            pos2(x, available.top()),
            vec2(self.width, available.height()),
        );
        let mut field = self.field(row, (row.height() - 2. * self.margin.y).max(0.));
        let mut slot = ui.new_child(
            UiBuilder::new()
                .id_salt(self.key.with("input"))
                .max_rect(field)
                .layout(Layout::top_down(if self.rtl {
                    Align::Max
                } else {
                    Align::Min
                })),
        );
        // An editor may enforce its own minimum width. It cannot draw or
        // register hits under the animated end action or in the margins.
        slot.shrink_clip_rect(Rect::from_min_max(
            field.min,
            pos2(field.right(), ui.clip_rect().bottom()),
        ));
        let (mut response, submitted) = input(&mut slot, args);
        let height = slot.min_size().y;
        field.set_height(height);
        row.set_height(height + 2. * self.margin.y);
        ui.advance_cursor_after_rect(row);
        response.interact_rect = response.interact_rect.intersect(field);
        let enabled = self.interactive && response.enabled();
        let activated = enabled && response.clicked();
        // A widget without an explicit editor ID can only be focused after
        // it returns. Follow its ID on subsequent passes, including Back.
        if enabled
            && (activated
                || (self.edit_id != response.id && ui.memory(|m| m.has_focus(self.edit_id))))
        {
            response.request_focus();
        }
        InputRow {
            row,
            field,
            response,
            clear: None,
            submitted: enabled && submitted,
            activated,
        }
    }
}

// SearchBarEnterTransition and its reverse use Compose's default
// expandHorizontally + slide spring (critical damping, stiffness 400).
// The results column expands with the same spring. Integrate the previous
// target up to the event time so a reversal retains both position and speed.
#[derive(Clone, Copy, Default)]
pub(super) struct Visibility {
    at: f64,
    value: f32,
    velocity: f32,
    target: f32,
    remainder_ns: u32,
}

impl Visibility {
    pub fn sample(&mut self, ui: &Ui, now: f64, expanded: bool, animate: bool) -> f32 {
        let target = f32::from(expanded);
        if animate && (self.value != self.target || self.velocity != 0.) {
            // Compose samples the cumulative play time in whole milliseconds.
            // Keep the sub-millisecond remainder across successive frames.
            let elapsed = (now * 1e9).round() - (self.at * 1e9).round();
            let ns = elapsed.min(2e9) as u32 + self.remainder_ns;
            self.remainder_ns = ns % 1_000_000;
            let dt = (ns / 1_000_000) as f32 * 0.001;
            let x = self.value - self.target;
            let b = self.velocity + 20. * x;
            let decay = (-20. * dt).exp();
            self.value = self.target + (x + b * dt) * decay;
            self.velocity = (self.velocity - 20. * b * dt) * decay;
        }
        self.at = now;
        if self.target != target || !animate {
            self.remainder_ns = 0;
        }
        self.target = target;
        // VisibilityThreshold for a normalized Float spring.
        if !animate || ((self.value - target).abs() < 0.01 && self.velocity.abs() < 0.01 * 20.) {
            self.value = target;
            self.velocity = 0.;
        } else {
            ui.ctx().request_repaint();
        }
        self.value.clamp(0., 1.)
    }
}
