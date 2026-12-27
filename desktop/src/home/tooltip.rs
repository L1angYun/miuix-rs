// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the Apache-2.0 component/TooltipSection.kt.

use egui::Ui;
use miuix::{Card, IconButton, RichTooltipBox, Symbol, TooltipBox};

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
            TooltipBox::new("Edit").show(ui, |ui| ui.add(IconButton::symbol(Symbol::Edit, "Edit")));
            ui.add_space(gap);
            RichTooltipBox::new(BODY)
                .title(TITLE)
                .action_text("Got it")
                .show(ui, |ui| ui.add(IconButton::symbol(Symbol::Info, TITLE)));
        });
    });
}
