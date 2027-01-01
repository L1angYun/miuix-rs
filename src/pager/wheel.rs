// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Apache-2.0 PagerNonTouchScroll.desktop.kt.

use super::{Event, InputState, MouseWheelUnit, Vec2};
use egui::{InputOptions, Modifiers, os::OperatingSystem, vec2};

pub(super) struct WheelDelta {
    pub x: f32,
    pub smooth: bool,
    pub diagonal: bool,
}

// Match egui's horizontal and vertical modifier policy before applying
// different unit widths to each axis. Shift can arrive already horizontal.
pub(super) fn axes(delta: Vec2, modifiers: Modifiers, options: &InputOptions) -> Vec2 {
    match (
        modifiers.matches_any(options.horizontal_scroll_modifier),
        modifiers.matches_any(options.vertical_scroll_modifier),
    ) {
        (true, false) => vec2(delta.x + delta.y, 0.),
        (false, true) => vec2(0., delta.x + delta.y),
        _ => delta,
    }
}

pub(super) fn project(
    input: &InputState,
    bounds_px: Vec2,
    os: OperatingSystem,
    options: &InputOptions,
) -> Option<WheelDelta> {
    let density = input.pixels_per_point();
    let mut x = 0.;
    let mut smooth = None;
    let mut diagonal = false;
    let mut vertical = false;
    for event in &input.events {
        let Event::MouseWheel {
            unit,
            delta,
            modifiers,
        } = *event
        else {
            continue;
        };
        if modifiers.command || modifiers.ctrl || modifiers.matches_any(options.zoom_modifier) {
            return None;
        }
        // The desktop adapter already applies the native sign, system line
        // count and (for Point events) pixel-to-point conversion.
        let delta = axes(delta, modifiers, options);
        let travel = match unit {
            MouseWheelUnit::Point => delta,
            MouseWheelUnit::Page => delta * bounds_px / density,
            MouseWheelUnit::Line => match os {
                OperatingSystem::Windows | OperatingSystem::Unknown => {
                    delta * (bounds_px / 20.) / density
                }
                OperatingSystem::Nix => {
                    delta * vec2(bounds_px.x.sqrt(), bounds_px.y.sqrt()) / density
                }
                OperatingSystem::Mac => delta * 10.,
                OperatingSystem::Android | OperatingSystem::IOS => {
                    delta * options.line_scroll_speed
                }
            },
        };
        // PagerScrollingLogic.canConsumeDelta compares projected distances
        // for each packet. A tie belongs to the vertical scrollable.
        if travel.x.abs() <= travel.y.abs() {
            vertical |= travel.y != 0.;
            continue;
        }
        diagonal |= travel.y != 0.;
        x += travel.x;
        smooth.get_or_insert(unit != MouseWheelUnit::Point);
    }
    // Apply the half-physical-pixel threshold to the sum, not each sample.
    if !x.is_finite() || x.abs() * density < 0.5 {
        return None;
    }
    Some(WheelDelta {
        x,
        smooth: smooth?,
        diagonal: diagonal && !vertical,
    })
}
