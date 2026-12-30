// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from the Apache-2.0 ArrowPreference.kt and RadioButtonPreference.kt.

use crate::{Colors, Palette, surfaces::BasicComponentColors};
use egui::{Color32, Ui};

/// Ink for a row's trailing value and chevron.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EndActionColors {
    pub color: Color32,
    pub disabled_color: Color32,
}

impl EndActionColors {
    pub fn of(ui: &Ui) -> Self {
        let scheme = Colors::of(ui);
        Self {
            color: scheme.on_surface_variant_actions,
            disabled_color: scheme.disabled_on_secondary_variant,
        }
    }

    pub const fn resolve(self, enabled: bool) -> Color32 {
        if enabled {
            self.color
        } else {
            self.disabled_color
        }
    }
}

/// Selected and unselected label roles for a radio preference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RadioButtonPreferenceColors {
    pub title_color: BasicComponentColors,
    pub selected_title_color: BasicComponentColors,
    pub summary_color: BasicComponentColors,
    pub selected_summary_color: BasicComponentColors,
}

impl RadioButtonPreferenceColors {
    pub fn of(ui: &Ui) -> Self {
        let (title_color, summary_color) = BasicComponentColors::defaults(ui);
        let primary = Palette::of(ui).primary;
        Self {
            title_color,
            selected_title_color: BasicComponentColors::new(primary, title_color.disabled_color),
            summary_color,
            selected_summary_color: BasicComponentColors::new(
                primary,
                summary_color.disabled_color,
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::{
        ArrowPreference, CheckboxPreference, RadioButtonPreference, RangeSliderPreference,
        SliderPreference, SwitchPreference,
    };
    use crate::{CheckboxColors, RadioButtonColors, SliderColors, SwitchColors};
    use egui::{CentralPanel, Context, FullOutput, Shape};

    fn draw(mut show: impl FnMut(&mut Ui)) -> FullOutput {
        let ctx = Context::default();
        Colors::fixed(false).apply(&ctx);
        ctx.style_mut(|s| s.animation_time = 0.);
        ctx.run(Default::default(), |ctx| {
            CentralPanel::default().show(ctx, &mut show);
        })
    }

    fn ink(out: &FullOutput, label: &str) -> Color32 {
        out.shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == label => {
                    Some(t.galley.job.sections[0].format.color)
                }
                _ => None,
            })
            .expect("visible label")
    }

    #[test]
    fn selected_radio_ink_and_indicator_are_independent_of_each_other_and_the_theme() {
        for enabled in [true, false] {
            for selected in [true, false] {
                let colors = RadioButtonPreferenceColors {
                    title_color: BasicComponentColors::new(Color32::RED, Color32::BLUE),
                    selected_title_color: BasicComponentColors::new(Color32::BROWN, Color32::GREEN),
                    summary_color: BasicComponentColors::new(Color32::GOLD, Color32::GRAY),
                    selected_summary_color: BasicComponentColors::new(
                        Color32::WHITE,
                        Color32::BLACK,
                    ),
                };
                let output = draw(|ui| {
                    let defaults = RadioButtonPreferenceColors::of(ui);
                    ui.add_enabled(
                        enabled,
                        RadioButtonPreference::new("Mode", selected)
                            .summary("Hint")
                            .clickable(false)
                            .colors(colors)
                            .radio_button_colors(RadioButtonColors {
                                selected: Color32::YELLOW,
                                disabled_selected: Color32::LIGHT_BLUE,
                            }),
                    );
                    assert_eq!(RadioButtonPreferenceColors::of(ui), defaults);
                });
                let (title, summary) = if selected {
                    (colors.selected_title_color, colors.selected_summary_color)
                } else {
                    (colors.title_color, colors.summary_color)
                };
                assert_eq!(ink(&output, "Mode"), title.resolve(enabled));
                assert_eq!(ink(&output, "Hint"), summary.resolve(enabled));
                let mark = if enabled {
                    Color32::YELLOW
                } else {
                    Color32::LIGHT_BLUE
                };
                assert_eq!(
                    output
                        .shapes
                        .iter()
                        .any(|s| matches!(&s.shape, Shape::Circle(c) if c.fill == mark)),
                    selected
                );
            }
        }
    }

    #[test]
    fn covered_switch_preference_keeps_its_own_label_and_thumb_colors() {
        for enabled in [false, true] {
            let output = draw(|ui| {
                let mut page = ui.new_child(
                    egui::UiBuilder::new().ui_stack_info(crate::nav::page_stack_info(ui, false)),
                );
                page.disable();
                page.set_opacity(ui.opacity());
                let label = BasicComponentColors::new(Color32::RED, Color32::BLUE);
                let colors = SwitchColors {
                    checked_thumb: Color32::GREEN,
                    disabled_checked_thumb: Color32::YELLOW,
                    ..SwitchColors::of(ui)
                };
                let hit = page.add(
                    SwitchPreference::new("Power", &mut true)
                        .enabled(enabled)
                        .summary("Hint")
                        .title_color(label)
                        .summary_color(label)
                        .switch_colors(colors),
                );
                assert!(!hit.enabled());
            });
            let text = if enabled { Color32::RED } else { Color32::BLUE };
            let thumb = if enabled {
                Color32::GREEN
            } else {
                Color32::YELLOW
            };
            assert_eq!(ink(&output, "Power"), text);
            assert_eq!(ink(&output, "Hint"), text);
            assert!(
                output
                    .shapes
                    .iter()
                    .any(|s| matches!(&s.shape, Shape::Circle(c) if c.fill == thumb))
            );
        }
    }

    #[test]
    fn preference_colors_reach_the_embedded_widgets_and_the_action_slot() {
        use Color32 as C;
        for enabled in [true, false] {
            let output = draw(|ui| {
                let track = SliderColors {
                    thumb: C::RED,
                    disabled_thumb: C::BLUE,
                    ..SliderColors::of(ui)
                };
                let switch = SwitchColors {
                    checked_thumb: C::GREEN,
                    disabled_checked_thumb: C::YELLOW,
                    ..SwitchColors::of(ui)
                };
                let checkbox = CheckboxColors {
                    checked_background: C::BROWN,
                    disabled_checked_background: C::GOLD,
                    ..CheckboxColors::of(ui)
                };
                let tint = EndActionColors {
                    color: C::DARK_RED,
                    disabled_color: C::DARK_BLUE,
                };
                ui.add_enabled(
                    enabled,
                    SwitchPreference::new("Switch", &mut true).switch_colors(switch),
                );
                ui.add_enabled(
                    enabled,
                    CheckboxPreference::read_only("Check", true).checkbox_colors(checkbox),
                );
                ui.add_enabled(
                    enabled,
                    SliderPreference::new("Single", &mut 0.25, 0.0..=1.)
                        .slider_colors(track)
                        .end_action_colors(tint)
                        .value_text("One"),
                );
                ui.add_enabled(
                    enabled,
                    RangeSliderPreference::new("Range", &mut [0.25, 0.75], 0.0..=1.)
                        .slider_colors(track)
                        .end_action_colors(tint)
                        .value_text("Two"),
                );
                ui.add_enabled(
                    enabled,
                    ArrowPreference::new("Arrow")
                        .end_action_colors(tint)
                        .value_text("Next"),
                );
            });
            let circles = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    Shape::Circle(c) => Some(c.fill),
                    _ => None,
                })
                .collect::<Vec<_>>();
            let (slider, check, switch, value) = if enabled {
                (C::RED, C::BROWN, C::GREEN, C::DARK_RED)
            } else {
                (C::BLUE, C::GOLD, C::YELLOW, C::DARK_BLUE)
            };
            assert!(circles.contains(&check) && circles.contains(&switch));
            assert_eq!(circles.iter().filter(|&&c| c == slider).count(), 3);
            for text in ["One", "Two", "Next"] {
                assert_eq!(ink(&output, text), value);
            }
        }
    }
}
