// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the Apache-2.0 DialogSection.kt and GlassDialogDemo.kt.

use super::{Password, group};
use crate::gpu::{OVERLAY_GLASS, dialog_backdrop};
use egui::{Align, Stroke, Ui, Vec2};
use miuix::{
    ArrowPreference, Button, Colors, Dialog, EdgeStroke, GlassDialog, GlassDialogButton,
    GlassDialogDefaults, GlassSecureTextField, GlassTextField,
    typography::{TextStyles, platform_dp},
};

#[cfg(test)]
#[path = "dialog_tests.rs"]
mod tests;

const WIDE_MESSAGE: &str = "Rotate to landscape to see the effect.";

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Kind {
    Standard,
    Glass,
    Wide,
    Centered,
}

impl Kind {
    fn title(self) -> &'static str {
        match self {
            Self::Standard => "Dialog",
            Self::Glass => "GlassDialog",
            Self::Wide => "Wide Dialog",
            Self::Centered => "Centered Dialog",
        }
    }

    fn description(self, window: bool) -> &'static str {
        match self {
            Self::Standard if window => "Standard dialog in a separate window",
            Self::Standard => "Standard overlay dialog",
            Self::Glass => "Dialog with a glass backdrop",
            Self::Wide => "Two-column layout in landscape",
            Self::Centered => "Centered layout on any screen size",
        }
    }
}

#[derive(Default)]
pub(super) struct DialogPage {
    // Keep the selected example mounted until its exit animation finishes.
    active: Option<(Kind, bool)>,
    pending: Option<(Kind, bool)>,
    open: bool,
    dismissal_frame: Option<u64>,
    nested: bool,
    text: String,
    password: Password,
}

impl DialogPage {
    // An owner may request a new host during dismissal. The current
    // scrim still blocks direct interaction with the underlying rows.
    fn present(&mut self, example: (Kind, bool)) {
        if self.active.is_some_and(|active| active != example) {
            self.pending = Some(example);
            self.open = false;
        } else {
            self.pending = None;
            self.active = Some(example);
            self.open = true;
        }
    }

    pub(super) fn show(&mut self, ui: &mut Ui) {
        let frame = ui.ctx().cumulative_frame_nr();
        // Retrying the modal hit map must not start the launcher's exit
        // spring before the panel's first animation frame.
        let held = self.open || self.dismissal_frame == Some(frame);
        for window in [false, true] {
            group(ui, if window { "Window" } else { "Overlay" }, 0, |ui| {
                for kind in [Kind::Standard, Kind::Glass, Kind::Wide, Kind::Centered] {
                    if window && kind == Kind::Glass {
                        continue;
                    }
                    let example = (kind, window);
                    let row = ArrowPreference::new(kind.title())
                        .summary(kind.description(window))
                        .hold_down_state(held && self.active == Some(example));
                    if ui.add(row).clicked() {
                        self.present(example);
                    }
                }
            });
        }
        let Some((kind, window)) = self.active else {
            return;
        };
        let was_open = self.open;
        let finished = if kind == Kind::Glass {
            glass_dialogs(
                ui,
                &mut self.open,
                &mut self.nested,
                &mut self.text,
                &mut self.password,
                Some(GlassDialogDefaults::stroke(&Colors::of(ui))),
            )
        } else {
            let screen = ui.ctx().screen_rect();
            let columns = kind == Kind::Wide && screen.width() > screen.height();
            let title = if columns { "" } else { kind.title() };
            let dialog = Dialog::new(title)
                .id(ui.id().with(("dialog-example", kind, window)))
                .window(window)
                .allow_dismiss(true);
            let dialog = match kind {
                Kind::Standard => dialog.summary(if window {
                    "A window-level dialog, no MiuixPopupHost required."
                } else {
                    "A dialog component inside MiuixPopupHost."
                }),
                Kind::Wide if columns => dialog.max_width(560.),
                Kind::Wide => dialog.summary(WIDE_MESSAGE),
                Kind::Centered => dialog.large_screen(true).summary(if window {
                    "Centered layout on any screen size."
                } else {
                    "largeScreen = true forces the centered presentation on any window size."
                }),
                Kind::Glass => unreachable!(),
            };
            dialog
                .show_in_ui(ui, &mut self.open, |ui| {
                    if columns {
                        wide_columns(ui);
                    } else if kind == Kind::Wide {
                        wide_actions(ui);
                    } else {
                        action_pair(ui, false);
                    }
                })
                .finished
        };
        if was_open && !self.open && !finished {
            // NavDisplay runs before the page and reads egui's previous modal.
            // Publish the closing scrim now so a fresh Back on the next frame
            // reaches the route. The exit clock still starts next frame.
            self.dismissal_frame = Some(frame);
            ui.ctx()
                .request_discard("Retire the dismissed example's modal layer");
        }
        if finished {
            self.active = self.pending.take();
            self.open = self.active.is_some();
            if self.open {
                ui.ctx()
                    .request_discard("Present the next dialog after dismissal");
                if !ui.ctx().will_discard() {
                    ui.ctx().request_repaint();
                }
            }
        }
    }
}

fn action_pair(ui: &mut Ui, glass: bool) {
    let gap = platform_dp(ui, if glass { 12. } else { 20. });
    ui.spacing_mut().item_spacing.x = gap;
    ui.horizontal(|ui| {
        // Row.weight gives the second action the extra pixel after spacing.
        let [first, last] =
            super::demo_widths(ui.available_width() - gap, [1.; 2], ui.pixels_per_point())
                .map(|w| w.max(1.));
        let (cancel, confirm) = if glass {
            (
                ui.add(GlassDialogButton::new("Cancel").width(first)),
                ui.add(GlassDialogButton::new("Confirm").primary().width(last)),
            )
        } else {
            (
                ui.add(Button::new("Cancel").width(first)),
                ui.add(Button::new("Confirm").primary().width(last)),
            )
        };
        if cancel.clicked() || confirm.clicked() {
            ui.close();
        }
    });
}

fn wide_actions(ui: &mut Ui) {
    ui.spacing_mut().item_spacing.y = platform_dp(ui, 12.);
    for (i, label) in ["Allow Once", "Always Allow", "Deny"]
        .into_iter()
        .enumerate()
    {
        let button = Button::new(label).width(ui.available_width());
        if ui
            .add(if i == 0 { button.primary() } else { button })
            .clicked()
        {
            ui.close();
        }
    }
}

fn wide_columns(ui: &mut Ui) {
    const DIVIDER: f32 = 0.75;
    let styles = TextStyles::of(ui);
    let colors = Colors::of(ui);
    let gap = platform_dp(ui, 8.);
    let scale = ui.pixels_per_point();
    let center = |extra: f32| (extra.max(0.) * 0.5 * scale).round() / scale;
    ui.spacing_mut().item_spacing.x = 2. * platform_dp(ui, 20.) + platform_dp(ui, DIVIDER);
    ui.columns(2, |columns| {
        let [left, right] = columns else { return };
        // Both columns fill the taller intrinsic height. Measure the actual
        // buttons, since a narrower column can wrap the actions as well.
        let key = right.unique_id().with("wide-dialog-action-inset");
        let inset = right.data(|d| d.get_temp::<f32>(key)).unwrap_or_default();
        right.add_space(inset);
        let actions_top = right.cursor().top();
        wide_actions(right);
        let actions_height = right.min_rect().bottom() - actions_top;
        let mut title = styles.title4.medium().layout_job(
            left,
            Kind::Wide.title(),
            colors.on_background,
            left.available_width(),
        );
        let mut summary = styles.body1.layout_job(
            left,
            WIDE_MESSAGE,
            colors.on_surface_secondary,
            left.available_width(),
        );
        title.halign = Align::Center;
        summary.halign = Align::Center;
        let title = left.painter().layout_job(title);
        let summary = left.painter().layout_job(summary);
        let height = title.size().y + gap + summary.size().y;
        let next = center(height - actions_height);
        if (next - inset).abs() * scale >= 0.5 {
            right.data_mut(|d| d.insert_temp(key, next));
            right.ctx().request_discard("Center wide dialog actions");
            if !right.ctx().will_discard() {
                right.ctx().request_repaint();
            }
        }
        left.spacing_mut().item_spacing.y = 0.;
        left.add_space(center(actions_height - height));
        left.vertical_centered(|ui| {
            ui.label(title);
            ui.add_space(gap);
            ui.label(summary);
        });
        let x = (left.max_rect().right() + right.max_rect().left()) / 2.;
        let range = left.min_rect().union(right.min_rect()).y_range();
        left.painter()
            .vline(x, range, Stroke::new(DIVIDER, colors.divider_line));
    });
}

/// Both dialogs sample the same page recording with their own animated scrim.
pub(crate) fn glass_dialogs(
    ui: &Ui,
    open: &mut bool,
    nested: &mut bool,
    text: &mut String,
    password: &mut Password,
    stroke: Option<EdgeStroke>,
) -> bool {
    let dialog = |title| {
        GlassDialog::new(title)
            .backdrop_texture(OVERLAY_GLASS)
            .capture_backdrop(dialog_backdrop)
            .edge_stroke(stroke)
    };
    let outer = dialog("Glass Dialog")
        .id(ui.id().with("glass-dialog"))
        .summary("Blurred background with the dialog's own three-layer material.")
        .allow_dismiss(!*nested)
        .show(ui.ctx(), open, |ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(platform_dp(ui, 12.));
            ui.add(GlassTextField::new(text).hint("Input something..."));
            let (value, mode, toggle) = password.parts();
            ui.add(
                GlassSecureTextField::new(value)
                    .hint("Password")
                    .text_obfuscation_mode(mode)
                    .trailing_content(toggle),
            );
            if ui
                .add(GlassDialogButton::new("Show Another Dialog").width(ui.available_width()))
                .clicked()
            {
                *nested = true;
            }
            action_pair(ui, true);
        });
    if !*open {
        *nested = false;
    }
    dialog("Another Glass Dialog")
        .id(ui.id().with("glass-dialog-child"))
        .summary("Stacked over the first dialog.")
        .show(ui.ctx(), nested, |ui| {
            if ui
                .add(
                    GlassDialogButton::new("Close")
                        .primary()
                        .width(ui.available_width()),
                )
                .clicked()
            {
                ui.close();
            }
        });
    if outer.finished {
        text.clear();
        *password = Password::default();
    }
    outer.finished
}
