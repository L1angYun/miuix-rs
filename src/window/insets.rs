// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from ProvideDisplayCutoutFix{,.android,.skiko}.kt and
// NavSystemCornerRadius{,.android,.skiko}.kt (Apache-2.0).

use crate::SafeInsets;
use egui::{InnerResponse, Ui, UiBuilder, UiStackInfo};

/// Safe edges reported by the two display-cutout sources, in physical
/// pixels ordered left, top, right, bottom. Missing dispatched data is zero.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DisplayCutoutSource {
    /// The dispatched DisplayCutout's safe edges, even when getInsets is zero.
    pub dispatched_px: [u32; 4],
    /// The cutout from the current window metrics, when available.
    pub metrics_px: Option<[u32; 4]>,
    /// Compare the entire current and maximum window bounds, including origins.
    /// Metrics can describe a cutout outside a floating or split window.
    /// This comparison also applies to navigation corners. Use true if unknown.
    pub matches_maximum_bounds: bool,
}

/// Current host window information for [WindowInsets::apply_nav_system_corner].
/// An attached API 31+ window can have no rounded corner, which is different
/// from having no window insets yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NavSystemCornerSource {
    /// Activity multi-window mode (Android API 24+), false when unavailable.
    pub in_multi_window_mode: bool,
    /// Compare the entire current and maximum bounds (API 30+), including
    /// their origins. Use true if window metrics are unavailable.
    pub matches_maximum_bounds: bool,
    /// Whether getRoundedCorner is supported (API 31+).
    pub has_window_insets_corner_api: bool,
    /// Whether rootWindowInsets is attached to the view.
    pub has_window_insets: bool,
    /// RoundedCorner.POSITION_BOTTOM_LEFT, or None for a square corner.
    pub bottom_left_radius_px: Option<i32>,
}

impl Default for NavSystemCornerSource {
    fn default() -> Self {
        Self {
            in_multi_window_mode: false,
            matches_maximum_bounds: true,
            has_window_insets_corner_api: false,
            has_window_insets: false,
            bottom_left_radius_px: None,
        }
    }
}

/// Keep one value per host window. Arrays are physical pixels ordered left,
/// top, right, bottom. Update live values during animations, independently
/// of the cached display-cutout supplement. No host data is needed on desktop.
///
/// ```
/// # fn page(ui: &mut egui::Ui) {
/// let mut window = miuix::WindowInsets::new([0, 48, 0, 32], [0; 4]);
/// window.apply_cutout(miuix::DisplayCutoutSource {
///     dispatched_px: [24, 0, 0, 0],
///     matches_maximum_bounds: true,
///     ..Default::default()
/// });
/// window.scope(ui, |ui| {
///     // The default scaffold consumes system bars and the corrected cutout.
///     miuix::Scaffold::new().show(ui, |ui| ui.label("Photos"));
/// });
/// # }
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WindowInsets {
    /// Live system bars, excluding the keyboard.
    pub system_bars_px: [u32; 4],
    /// Live display-cutout type insets, independent of the safe-edge supplement.
    pub display_cutout_px: [u32; 4],
    /// Bottom-left radius in physical pixels. Android hosts should set both
    /// radii together via [Self::apply_nav_system_corner].
    pub bottom_left_radius_px: u32,
    /// Framework rounded_corner_radius_bottom, only before API 31 or attachment.
    pub fallback_radius_px: u32,
    non_maximum_bounds: bool,
    supplement_px: Option<[u32; 4]>,
}

impl WindowInsets {
    /// Start a host with live system bars and cutout type insets in pixels.
    pub fn new(system_bars_px: [u32; 4], display_cutout_px: [u32; 4]) -> Self {
        Self {
            system_bars_px,
            display_cutout_px,
            ..Default::default()
        }
    }

    /// Refresh on every regular insets dispatch, including rotation and resize.
    /// Android hosts with API 30+ can provide these sources. A regular dispatch
    /// without a cutout clears any stale supplement.
    pub fn apply_cutout(&mut self, source: DisplayCutoutSource) {
        self.non_maximum_bounds = !source.matches_maximum_bounds;
        self.supplement_px = Some(
            source
                .metrics_px
                .filter(|_| source.matches_maximum_bounds)
                .unwrap_or(source.dispatched_px),
        );
    }

    /// Use on animation progress instead of [Self::apply_cutout]. Query metrics
    /// only if the animation started before the first regular dispatch.
    pub fn progress_cutout(&mut self, read: impl FnOnce() -> DisplayCutoutSource) {
        if self.supplement_px.is_none() {
            self.apply_cutout(read());
        }
    }

    /// Refresh after layout, window configuration changes and insets dispatch,
    /// independently of the cached cutout supplement. If also calling
    /// [Self::apply_cutout], use the same bounds comparison in both or call
    /// this method last.
    ///
    /// The resource lookup runs only for fullscreen windows before API 31
    /// or before root insets attach. Return zero for a missing resource.
    pub fn apply_nav_system_corner(
        &mut self,
        source: NavSystemCornerSource,
        resource_radius_px: impl FnOnce() -> i32,
    ) {
        self.non_maximum_bounds = !source.matches_maximum_bounds;
        // Replace both values to avoid reviving a stale screen dimension
        // when attached insets explicitly report a square corner.
        (self.bottom_left_radius_px, self.fallback_radius_px) =
            if source.in_multi_window_mode || self.non_maximum_bounds {
                (0, 0)
            } else if source.has_window_insets_corner_api && source.has_window_insets {
                (
                    source.bottom_left_radius_px.unwrap_or_default().max(0) as u32,
                    0,
                )
            } else {
                (0, resource_radius_px().max(0) as u32)
            };
    }

    /// Supply a window or overlay root. A nested root replaces the inherited
    /// measurements and starts with no consumed edges.
    pub fn scope<R>(&self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        Scope {
            host: *self,
            disabled: !Self::display_cutout_fix_enabled(ui),
            ..Default::default()
        }
        .show(ui, content)
    }

    /// Override only the supplement in this subtree. Live system bars, cutout
    /// type insets and system corner radius are still available when disabled.
    pub fn with_display_cutout_fix<R>(
        ui: &mut Ui,
        enabled: bool,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        Scope {
            disabled: !enabled,
            ..Scope::of(ui).unwrap_or_default()
        }
        .show(ui, content)
    }

    /// Whether cutout correction is enabled here. Defaults to true.
    pub fn display_cutout_fix_enabled(ui: &Ui) -> bool {
        Scope::of(ui).is_none_or(|s| !s.disabled)
    }

    /// Local display cutout in logical points, before parent padding.
    pub fn display_cutout(ui: &Ui) -> SafeInsets {
        let scope = Scope::of(ui).unwrap_or_default();
        points(scope.cutout(), ui.pixels_per_point())
    }

    /// Union of system bars and the corrected cutout in logical points,
    /// before parent padding. Suitable for a separate overlay.
    pub fn safe_insets(ui: &Ui) -> SafeInsets {
        Scope::of(ui).unwrap_or_default().safe(ui)
    }

    /// The navigation corner radius in logical points. Returns zero for
    /// non-fullscreen windows and without a host source. Navigation effects
    /// opt in to this value explicitly.
    pub fn nav_system_corner_radius(ui: &Ui) -> f32 {
        let host = Scope::of(ui).unwrap_or_default().host;
        let radius = if host.non_maximum_bounds {
            0
        } else if host.bottom_left_radius_px > 0 {
            host.bottom_left_radius_px
        } else {
            host.fallback_radius_px
        };
        radius as f32 / ui.pixels_per_point()
    }
}

fn points(edges: [u32; 4], density: f32) -> SafeInsets {
    let [left, top, right, bottom] = edges.map(|px| px as f32 / density);
    SafeInsets {
        left,
        top,
        right,
        bottom,
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Scope {
    host: WindowInsets,
    disabled: bool,
    consumed: SafeInsets,
}

impl Scope {
    const TAG: &'static str = "miuix.window.insets";

    pub(crate) fn of(ui: &Ui) -> Option<Self> {
        ui.stack()
            .iter()
            .find_map(|s| s.tags().get_downcast::<Self>(Self::TAG).copied())
    }

    fn show<R>(self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let info = UiStackInfo::default().with_tag_value(Self::TAG, self);
        ui.scope_builder(UiBuilder::new().ui_stack_info(info), content)
    }

    fn cutout(self) -> [u32; 4] {
        let live = self.host.display_cutout_px;
        match self.host.supplement_px {
            Some(extra) if !self.disabled => std::array::from_fn(|i| live[i].max(extra[i])),
            _ => live,
        }
    }

    fn safe(self, ui: &Ui) -> SafeInsets {
        let cutout = self.cutout();
        let edges = std::array::from_fn(|i| self.host.system_bars_px[i].max(cutout[i]));
        points(edges, ui.pixels_per_point())
    }

    pub(crate) fn remaining(self, ui: &Ui) -> SafeInsets {
        let safe = self.safe(ui);
        SafeInsets {
            left: (safe.left - self.consumed.left).max(0.),
            top: (safe.top - self.consumed.top).max(0.),
            right: (safe.right - self.consumed.right).max(0.),
            bottom: (safe.bottom - self.consumed.bottom).max(0.),
        }
    }

    pub(crate) fn consume(mut self, padding: SafeInsets) -> UiStackInfo {
        self.consumed.left += padding.left;
        self.consumed.top += padding.top;
        self.consumed.right += padding.right;
        self.consumed.bottom += padding.bottom;
        UiStackInfo::default().with_tag_value(Self::TAG, self)
    }
}

/// Keep window information available to nested popups across a detached Ui
/// boundary. Forward the original scope without applying padding here.
pub(crate) fn overlay_info(owner: &Ui) -> UiStackInfo {
    let mut info = crate::menus::direction_info(crate::controls::reading_rtl(owner));
    if let Some(frame) = crate::WindowComponentFrame::of(owner) {
        info = frame.attach(info);
    }
    if let Some(scope) = Scope::of(owner) {
        info = info.with_tag_value(Scope::TAG, scope);
    }
    info
}

#[cfg(test)]
mod tests;
